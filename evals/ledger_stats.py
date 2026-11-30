#!/usr/bin/env python3
"""Read-only measurements over session JSONL (issues #1356, #1357, #1359).

Three questions, answered from the session ledgers alone (no runtime
logging, nothing is written into the sessions it scans):

  edit        How often does `edit_file` fail, and how much of what the model
              writes into an edit is the old text it had to retype? (#1356:
              is a line-anchored edit mode worth building?)
  compaction  How many sessions reach a compaction, and how long is the gap
              in front of it? (#1357: is background compaction worth a design
              note?)
  cycles      How many tool calls are spent between a failed build or check
              command and the edit that follows it? (#1359: is an inner-loop
              diagnostics tool worth a design note?)

Usage:
  python3 evals/ledger_stats.py <session-dir-or-file>... [--only edit|compaction|cycles]
                                [--build-re REGEX] [--json]

Each path is scanned recursively for `*.jsonl`. A session line is either one
record object or an array of them (batched appends); both are read. Bad lines
are skipped. Counts only: no prompt, command or file content is printed.

What the numbers are, and are not:
  * "Model" is the session's `fact/model` register at the time of the call (an
    override, see config/session_settings.rs): a session that never set one
    reports `default (no override)`, and the ledger does not record which model
    that default was. Group by it only when sessions set their model.
  * A file counts as a session only when it starts with a `header` record.
  * A failed tool call is an `error` entry whose parentId is the intent. A
    `run_command` that ran but exited non-zero is a `tool_result` with
    output.status != 0.
  * Edit "tokens" are an ESTIMATE (characters / 4). The ledger does not record
    the tokens of one tool call's arguments.
  * The compaction gap is an UPPER BOUND of the summary call: the time between
    the entry before the compaction entry and the compaction entry. When the
    compaction ran between two turns of a chat, the gap includes the owner's
    idle time. In a mission there is no idle time.
  * A "cycle" starts at a failed build/check command and ends at the next
    edit_file/write_file call; a successful build in between ends the search
    without a cycle. The default build/check pattern is a heuristic for
    common tools; pass --build-re for yours.
"""

import argparse
import json
import re
import statistics
import sys
from pathlib import Path

EDIT_TOOLS = ("edit_file", "write_file")
NO_OVERRIDE = "default (no override)"
DEFAULT_BUILD_RE = (
    r"(^|[\s;&|(])("
    r"cargo\s+(check|build|clippy|test|nextest)"
    r"|go\s+(build|vet|test)"
    r"|tsc"
    r"|make"
    r"|(npm|pnpm|yarn)\s+(run\s+)?(build|test|lint)"
    r"|pytest"
    r"|python3?\s+-m\s+(pytest|unittest|mypy)"
    r"|mvn\s+(compile|test)"
    r"|dotnet\s+(build|test)"
    r")(\s|$)"
)
EDIT_REASONS = (
    ("stale_anchor", "stale anchor"),
    ("not_found", "old_text not found"),
    ("ambiguous", "old_text matches"),
)


def iter_records(path: Path):
    """Records of one session file, in order; bad lines are skipped."""
    for line in path.read_text(errors="replace").splitlines():
        line = line.strip().rstrip(",")
        if not line:
            continue
        try:
            obj = json.loads(line)
        except ValueError:
            continue
        for r in obj if isinstance(obj, list) else [obj]:
            if isinstance(r, dict):
                yield r


def _usage_tokens(usage):
    """(prompt, completion) tokens of one usage payload, None when absent."""
    if not isinstance(usage, dict):
        return None, None
    p = usage.get("prompt_tokens", usage.get("input_tokens"))
    c = usage.get("completion_tokens", usage.get("output_tokens"))
    return p, c


def scan_session(path: Path) -> dict:
    """One pass over one session: tool calls, their outcomes, compactions."""
    calls = []  # {"id","tool","input","ts"}
    outcome = {}  # intent id -> {"failed": bool, "error": str|None}
    compactions = []
    usage_by_entry = {}
    usage_rows = 0
    model = None  # the fact/model override in force right now
    has_header = False
    prev_ts = None
    first_ts = last_ts = None
    for r in iter_records(path):
        kind = r.get("kind")
        if kind == "header":
            has_header = True
            continue
        if kind == "usage":
            usage_rows += 1
            usage_by_entry[r.get("entryId")] = r.get("usage")
            continue
        if kind == "register":
            if r.get("namespace") == "fact" and r.get("key") == "model":
                if r.get("op") == "delete":
                    model = None
                elif isinstance(r.get("value"), str):
                    model = r["value"]
            continue
        if kind != "entry":
            continue
        t = r.get("type")
        p = r.get("payload") or {}
        ts = r.get("timestamp") if isinstance(r.get("timestamp"), (int, float)) else None
        if t == "intent" and p.get("tool"):
            calls.append(
                {
                    "id": r.get("id"),
                    "tool": p["tool"],
                    "input": p.get("input") or {},
                    "ts": ts,
                    "model": model or NO_OVERRIDE,
                }
            )
        elif t == "error" and r.get("parentId"):
            outcome[r["parentId"]] = {"failed": True, "error": str(p.get("error", ""))}
        elif t == "tool_result" and r.get("parentId"):
            out = p.get("output")
            status = out.get("status") if isinstance(out, dict) else None
            failed = p.get("ok") is False or (isinstance(status, int) and status != 0)
            outcome[r["parentId"]] = {"failed": failed, "error": None}
        elif t == "compaction":
            compactions.append(
                {
                    "id": r.get("id"),
                    "ts": ts,
                    "prev_ts": prev_ts,
                    "prompt_tokens_before": p.get("prompt_tokens_before"),
                    "compacted_entries": p.get("compacted_entries"),
                    "usage_rows_before": usage_rows,
                }
            )
        if ts is not None:
            first_ts = ts if first_ts is None else first_ts
            last_ts = ts
            prev_ts = ts
    for c in compactions:
        c["gap_ms"] = (
            c["ts"] - c["prev_ts"] if c["ts"] is not None and c["prev_ts"] is not None else None
        )
        c["summary_prompt_tokens"], c["summary_completion_tokens"] = _usage_tokens(
            usage_by_entry.get(c["id"])
        )
    if not has_header:
        return None  # not a session ledger
    return {
        "path": str(path),
        "calls": calls,
        "outcome": outcome,
        "compactions": compactions,
        "wall_ms": (last_ts - first_ts) if first_ts is not None else 0,
        "usage_rows": usage_rows,
    }


def collect(paths):
    files = []
    for p in map(Path, paths):
        if not p.exists():
            raise FileNotFoundError(f"no such file or directory: {p}")
        files += sorted(p.rglob("*.jsonl")) if p.is_dir() else [p]
    return [s for s in map(scan_session, files) if s is not None]


def _classify_edit_error(msg: str) -> str:
    for name, needle in EDIT_REASONS:
        if needle in msg:
            return name
    return "other"


def edit_report(sessions) -> dict:
    """Per model: edit_file calls, failures by reason, retries, old-text share."""
    per = {}
    for idx, s in enumerate(sessions):
        prev_failed_path = None
        for c in s["calls"]:
            if c["tool"] != "edit_file":
                continue
            m = per.setdefault(
                c["model"],
                {
                    "sessions": 0, "calls": 0, "failed": 0, "retries": 0,
                    "old_text_chars": 0, "new_text_chars": 0,
                    **{n: 0 for n, _ in EDIT_REASONS}, "other": 0,
                    "_seen": set(),
                },
            )
            if idx not in m["_seen"]:
                m["_seen"].add(idx)
                m["sessions"] += 1
            m["calls"] += 1
            old = c["input"].get("old_text")
            new = c["input"].get("new_text")
            m["old_text_chars"] += len(old) if isinstance(old, str) else 0
            m["new_text_chars"] += len(new) if isinstance(new, str) else 0
            o = s["outcome"].get(c["id"], {"failed": False, "error": None})
            path = c["input"].get("path")
            if prev_failed_path is not None and path == prev_failed_path:
                m["retries"] += 1
            if o["failed"]:
                m["failed"] += 1
                m[_classify_edit_error(o["error"] or "")] += 1
                prev_failed_path = path
            else:
                prev_failed_path = None
    for m in per.values():
        m.pop("_seen", None)
        total = m["old_text_chars"] + m["new_text_chars"]
        m["failure_share"] = m["failed"] / m["calls"] if m["calls"] else None
        m["old_text_share_chars"] = m["old_text_chars"] / total if total else None
        m["est_old_text_tokens"] = m["old_text_chars"] // 4
        m["est_new_text_tokens"] = m["new_text_chars"] // 4
    return per


def compaction_report(sessions) -> dict:
    n = len(sessions)
    with_c = [s for s in sessions if s["compactions"]]
    gaps = [c["gap_ms"] for s in with_c for c in s["compactions"] if c["gap_ms"] is not None]
    gap_sum = sum(gaps)
    wall = sum(s["wall_ms"] for s in with_c)
    before = [c["usage_rows_before"] for s in with_c for c in s["compactions"][:1]]
    return {
        "sessions": n,
        "sessions_with_compaction": len(with_c),
        "compactions": sum(len(s["compactions"]) for s in sessions),
        "gap_ms_median": statistics.median(gaps) if gaps else None,
        "gap_ms_max": max(gaps) if gaps else None,
        "gap_ms_total": gap_sum,
        "wall_ms_of_those_sessions": wall,
        "gap_share_of_wall": gap_sum / wall if wall else None,
        "model_calls_before_first_compaction_median": statistics.median(before) if before else None,
        "summary_completion_tokens_total": sum(
            c["summary_completion_tokens"] or 0 for s in with_c for c in s["compactions"]
        ),
    }


def cycles_report(sessions, build_re) -> dict:
    rx = re.compile(build_re)
    total_calls = builds = failed_builds = cycles = in_cycles = 0
    sizes = []
    for s in sessions:
        calls = s["calls"]
        total_calls += len(calls)
        i = 0
        while i < len(calls):
            c = calls[i]
            cmd = c["input"].get("command") if c["tool"] == "run_command" else None
            if not (isinstance(cmd, str) and rx.search(cmd)):
                i += 1
                continue
            builds += 1
            if not s["outcome"].get(c["id"], {}).get("failed"):
                i += 1
                continue
            failed_builds += 1
            # a failed build/check: look ahead for the edit that answers it
            j = i + 1
            end = None
            while j < len(calls):
                d = calls[j]
                dcmd = d["input"].get("command") if d["tool"] == "run_command" else None
                if d["tool"] in EDIT_TOOLS:
                    end = j
                    break
                if (
                    isinstance(dcmd, str)
                    and rx.search(dcmd)
                    and not s["outcome"].get(d["id"], {}).get("failed")
                ):
                    break  # a successful build before any edit: no cycle
                j += 1
            if end is None:
                i += 1
                continue
            cycles += 1
            sizes.append(end - i + 1)
            in_cycles += end - i + 1
            i = end + 1
    return {
        "tool_calls": total_calls,
        "build_or_check_calls": builds,
        "failed_build_or_check_calls": failed_builds,
        "cycles": cycles,
        "calls_in_cycles": in_cycles,
        "share_of_tool_calls": in_cycles / total_calls if total_calls else None,
        "calls_per_cycle_median": statistics.median(sizes) if sizes else None,
    }


def _pct(x):
    return "n/a" if x is None else f"{100 * x:.1f}%"


def _print_edit(per):
    print("== edit_file (issue #1356), grouped by the model override in force")
    if not per:
        print("  no edit_file calls")
    for model, m in sorted(per.items()):
        print(f"  model {model}: {m['sessions']} session(s), {m['calls']} edit_file call(s)")
        print(
            f"    failed {m['failed']} ({_pct(m['failure_share'])}): "
            f"stale_anchor {m['stale_anchor']}, old_text_not_found {m['not_found']}, "
            f"ambiguous {m['ambiguous']}, other {m['other']}; retried on the same path {m['retries']}"
        )
        print(
            f"    old_text {_pct(m['old_text_share_chars'])} of the edit characters "
            f"(~{m['est_old_text_tokens']} of ~{m['est_old_text_tokens'] + m['est_new_text_tokens']} "
            "tokens, estimate = chars/4)"
        )


def _print_compaction(c):
    print("== compaction (issue #1357)")
    print(
        f"  {c['sessions_with_compaction']} of {c['sessions']} session(s) reached a compaction; "
        f"{c['compactions']} compaction(s)"
    )
    if c["compactions"]:
        print(
            f"  gap in front of a compaction (upper bound): median {c['gap_ms_median']} ms, "
            f"max {c['gap_ms_max']} ms; {_pct(c['gap_share_of_wall'])} of the wall time of those sessions"
        )
        print(
            f"  model calls before the first compaction (median): "
            f"{c['model_calls_before_first_compaction_median']}"
        )


def _print_cycles(c):
    print("== compile-fix cycles (issue #1359)")
    print(
        f"  {c['tool_calls']} tool call(s), {c['build_or_check_calls']} build/check, "
        f"{c['failed_build_or_check_calls']} failed"
    )
    print(
        f"  {c['cycles']} cycle(s) = failed build/check to the next edit; "
        f"{c['calls_in_cycles']} call(s) = {_pct(c['share_of_tool_calls'])} of all tool calls; "
        f"median {c['calls_per_cycle_median']} call(s) per cycle"
    )


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("paths", nargs="+")
    ap.add_argument("--only", choices=("edit", "compaction", "cycles"))
    ap.add_argument("--build-re", default=DEFAULT_BUILD_RE)
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args(argv)
    try:
        sessions = collect(a.paths)
    except FileNotFoundError as e:
        print(f"ledger_stats: {e}", file=sys.stderr)
        return 2
    out = {"sessions": len(sessions)}
    if a.only in (None, "edit"):
        out["edit"] = edit_report(sessions)
    if a.only in (None, "compaction"):
        out["compaction"] = compaction_report(sessions)
    if a.only in (None, "cycles"):
        out["cycles"] = cycles_report(sessions, a.build_re)
    if a.json:
        json.dump(out, sys.stdout, indent=2)
        print()
        return 0
    print(f"sessions scanned: {out['sessions']}")
    if "edit" in out:
        _print_edit(out["edit"])
    if "compaction" in out:
        _print_compaction(out["compaction"])
    if "cycles" in out:
        _print_cycles(out["cycles"])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
