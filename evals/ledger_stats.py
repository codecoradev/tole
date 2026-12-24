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
  python3 evals/ledger_stats.py [<session-dir-or-file>...] [--only edit|compaction|cycles]
                                [--build-re REGEX] [--json]

With no path, `.tole/sessions` under the current directory is scanned (the
default of `tole --sessions-dir`). Each path is scanned recursively for
`*.jsonl`, streamed line by line, never written. A session line is either one
record object or an array of them (batched appends); both are read. Bad lines
are skipped. Counts only: no prompt, command or file content is printed.

What the numbers are, and are not:
  * "Model" is the model the provider call that asked for the tool ran on: the
    `tole_model.model` of the usage row in front of the call (#1521; the summary
    call of a compaction and an advisor's call have rows of their own, which say
    nothing about the turn's model). It is the name the request asked for, so a
    gateway alias stays an alias. A row without it (an older ledger, or a
    provider that does not say) falls back to the session's `fact/model` register
    at the time of the call (an override, see config/session_settings.rs), and
    without one the call reports `default (no override)`: which model that was
    is not known. File order is what counts, so a ledger that an embedder
    rewrote with `Storage::compact()` (usage rows last) falls back too.
  * A file counts as a session only when its first record is a `header`.
  * A fork (`forkedFrom` in its header) holds a copy of its parent's entries up
    to the fork point; those copied entries are skipped, so a parent's edits and
    compactions are not counted twice. A fork also does not copy registers or
    usage rows; its own calls bring usage rows of their own.
  * An `error` entry under an `edit_file` intent is a tool verdict only when the tool
    wrote it. The turn loop also writes error entries for a call that never ran
    ("not executed: an earlier call in this batch failed", "cancelled before
    execution", "interrupted: ...", "replay denied ..."); those are counted apart
    (`not_executed`, `cancelled`, `interrupted`, `replay_denied`, plus `unsettled`
    for a call with no outcome) and stay out of failed, retries, landing and the
    failure share. A failed tool call is an `error` entry whose parentId is the intent. A
    `run_command` that ran but exited non-zero is a `tool_result` with
    output.status != 0.
  * Edit "tokens" are an ESTIMATE (characters / 4). The ledger does not record
    the tokens of one tool call's arguments.
  * The compaction gap is an UPPER BOUND of the summary call: the time between
    the entry before the compaction entry and the compaction entry. When the
    compaction ran between two turns of a chat, the gap includes the owner's
    idle time. An unattended mission that never waits for an approval has
    none; one that was stopped and resumed, or that waited, can.
  * A "cycle" starts at a failed build/check command and ends at the next
    edit_file/write_file call; a successful build in between ends the search
    without a cycle. `run_command` has no shell, so the program is argv[0]: the
    pattern is searched in the first four argv words joined by spaces (so
    `echo cargo test` and `git commit -m "make it"` are not builds). The
    default pattern is a heuristic for common tools; pass --build-re for yours.
  * Records of an unexpected shape (valid JSON, wrong field types) are skipped,
    never fatal.
"""

import argparse
import json
import re
import shlex
import statistics
import sys
from pathlib import Path

EDIT_TOOLS = ("edit_file", "write_file")
NO_OVERRIDE = "default (no override)"
# `tole --sessions-dir` defaults to `.tole/sessions` under the cwd (main.rs).
DEFAULT_SESSIONS_DIR = ".tole/sessions"
DEFAULT_BUILD_RE = (
    r"^("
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
HEAD_WORDS = 4
COMMAND_KEEP_CHARS = 512
# Failure classes of `edit_file`, matched against the tool's own error text
# (crates/tole-core/src/tools/file_tools.rs). First match wins; the rest is
# "other".
#   bad_args       a required field (path, old_hash, old_text, new_text) is missing
#   path_refused   the path escapes the jail, is not inside the workspace, or is not found there
#   file_unusable  a directory, unreadable (stat/read), or over the size cap
EDIT_REASONS = (
    ("stale_anchor", "stale anchor"),
    ("not_found", "old_text not found"),
    ("ambiguous", "old_text matches"),
    ("bad_args", "edit_file: missing '"),
    ("path_refused", "path escapes the jail"),
    ("path_refused", "path is not inside the workspace"),
    ("path_refused", "not found in jail"),
    ("path_refused", "cannot resolve jail root"),
    ("file_unusable", "is a directory"),
    ("file_unusable", "edit_file: stat "),
    ("file_unusable", "edit_file: read "),
    ("file_unusable", "bytes (max "),
)
# Error entries that are NOT a verdict of the tool: the call never ran (or its
# outcome is unknown), written by the turn loop (crates/tole-core/src/turn/).
# They are counted apart and stay out of failed, retries, landing and the
# failure share. Matched on the start of the text, in this order.
EDIT_NON_VERDICTS = (
    ("not_executed", "not executed: an earlier call in this batch failed"),
    ("cancelled", "cancelled before execution"),
    ("interrupted", "interrupted: "),
    ("replay_denied", "replay denied"),
)
NON_VERDICT_CLASSES = tuple(n for n, _ in EDIT_NON_VERDICTS) + ("unsettled",)
ERROR_KEEP_CHARS = 200  # the error text kept per edit_file call; enough for every needle above
EDIT_CLASSES = ("stale_anchor", "not_found", "ambiguous", "bad_args", "path_refused", "file_unusable", "other")


def iter_records(path: Path):
    """Records of one session file, in order; bad lines are skipped.

    Streams the file line by line, so memory is bounded by the longest line and
    not by the file. A torn last line (a writer killed mid-append) is just a
    bad line."""
    try:
        f = open(path, "r", encoding="utf-8", errors="replace")
    except OSError:
        return
    with f:
        while True:
            try:
                line = f.readline()
            except OSError:
                return
            if not line:
                return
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
    """(prompt, completion) tokens of one usage payload; None when absent or not a number."""
    if not isinstance(usage, dict):
        return None, None

    def num(v):
        return v if isinstance(v, int) and not isinstance(v, bool) else None

    return (
        num(usage.get("prompt_tokens", usage.get("input_tokens"))),
        num(usage.get("completion_tokens", usage.get("output_tokens"))),
    )


def _str(x):
    return x if isinstance(x, str) else None


def _dict(x):
    return x if isinstance(x, dict) else {}


def _recorded_model(usage):
    """The model a usage row says answered (`tole_model`, #1521), or None."""
    return _str(_dict(_dict(usage).get("tole_model")).get("model")) or None


def _slim_input(tool, inp):
    """What the reports read of one call's input, so a huge session does not hold
    every file body it edited: edit_file keeps the path and the two lengths,
    run_command the first characters of the command, any other tool nothing."""
    if tool == "edit_file":
        old, new = inp.get("old_text"), inp.get("new_text")
        return {
            "path": inp.get("path") if isinstance(inp.get("path"), str) else None,
            "old_text_len": len(old) if isinstance(old, str) else 0,
            "new_text_len": len(new) if isinstance(new, str) else 0,
        }
    if tool == "run_command" and isinstance(inp.get("command"), str):
        return {"command": inp["command"][:COMMAND_KEEP_CHARS]}
    return {}


def scan_session(path: Path):
    """One pass over one session: tool calls, their outcomes, compactions.
    None when the file is not a session ledger (its first record is no header)."""
    calls = []  # {"id","tool","input","ts","model"}
    outcome = {}  # intent id -> {"failed": bool, "error": str|None}
    edit_ids = set()  # ids of edit_file intents: only theirs keep the error text
    compactions = []
    compaction_ids = set()
    usage_by_entry = {}
    usage_rows = 0
    model = None  # the fact/model override in force right now
    answered = None  # the model the last step's usage row recorded, if it did
    prev_ts = None
    first_ts = last_ts = None
    skip_until = None  # a fork: entries up to this id are the parent's
    first = True
    for r in iter_records(path):
        kind = r.get("kind")
        if first:
            first = False
            if kind != "header":
                return None
            skip_until = _str(_dict(r.get("forkedFrom")).get("entry"))
            continue
        if kind == "header":
            continue
        if kind == "usage":
            u = r.get("usage")
            if any(isinstance(t, int) for t in _usage_tokens(u)):
                usage_rows += 1  # a provider-reported step (a row with only wire stats is not)
            eid = _str(r.get("entryId"))
            if eid is not None:
                usage_by_entry[eid] = u
            if eid not in compaction_ids and _dict(u).get("role") != "advisor":
                answered = _recorded_model(u)  # None (an older row): back to the override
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
        if skip_until is not None:
            if r.get("id") == skip_until:
                skip_until = None
            continue  # copied from the parent session
        t = r.get("type")
        p = _dict(r.get("payload"))
        rid = _str(r.get("id"))
        parent = _str(r.get("parentId"))
        ts = r.get("timestamp") if isinstance(r.get("timestamp"), (int, float)) else None
        if t == "intent" and _str(p.get("tool")):
            if p["tool"] == "edit_file" and rid is not None:
                edit_ids.add(rid)
            calls.append(
                {
                    "id": rid,
                    "tool": p["tool"],
                    "input": _slim_input(p["tool"], _dict(p.get("input"))),
                    "ts": ts,
                    "model": answered or model or NO_OVERRIDE,
                }
            )
        elif t == "error" and parent:
            text = str(p.get("error", ""))[:ERROR_KEEP_CHARS] if parent in edit_ids else ""
            outcome[parent] = {"failed": True, "error": text}
        elif t == "tool_result" and parent:
            out = p.get("output")
            status = out.get("status") if isinstance(out, dict) else None
            failed = p.get("ok") is False or (isinstance(status, int) and status != 0)
            outcome[parent] = {"failed": failed, "error": None}
        elif t == "compaction":
            if rid is not None:
                compaction_ids.add(rid)
            compactions.append(
                {
                    "id": rid,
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
    return [s for s in (scan_session(f) for f in files if f.is_file()) if s is not None]


def _classify_edit_error(msg: str) -> str:
    """A tool verdict class, a non-verdict class (EDIT_NON_VERDICTS) or "other"."""
    text = msg.lstrip()
    for name, prefix in EDIT_NON_VERDICTS:
        if text.startswith(prefix):
            return name
    for name, needle in EDIT_REASONS:
        if needle in msg:
            return name
    return "other"


def edit_report(sessions) -> dict:
    """Per model: edit_file calls, failures by reason, retries, old-text share.

    `failed`, `retries`, landing and `failure_share` (failed / verdict_calls) count only
    calls the tool gave a verdict on. A call whose error entry is a non-verdict
    (not executed, cancelled, interrupted, replay denied) or that has no outcome
    is counted in its own field and in `calls`, and its text still counts toward
    the old/new share (the model wrote it). Edge cases of "landed": paths are
    compared as written (`a.rs` and `./a.rs` differ); a `write_file` of the path
    does not clear a pending failure; only a settled, successful `edit_file`
    lands."""
    per = {}
    for idx, s in enumerate(sessions):
        prev_failed_path = None
        pending = {}  # path -> failed attempts since the last landed edit of it
        for c in s["calls"]:
            if c["tool"] != "edit_file":
                continue
            m = per.setdefault(
                c["model"],
                {
                    "sessions": 0, "calls": 0, "failed": 0, "retries": 0,
                    "landed_after_failure": 0, "failed_attempts_before_landing": 0,
                    "old_text_chars": 0, "new_text_chars": 0,
                    "verdict_calls": 0,
                    **{n: 0 for n in EDIT_CLASSES},
                    **{n: 0 for n in NON_VERDICT_CLASSES},
                    "_seen": set(),
                },
            )
            if idx not in m["_seen"]:
                m["_seen"].add(idx)
                m["sessions"] += 1
            m["calls"] += 1
            m["old_text_chars"] += c["input"].get("old_text_len", 0)
            m["new_text_chars"] += c["input"].get("new_text_len", 0)
            o = s["outcome"].get(c["id"])
            path = c["input"].get("path")
            if o is None:
                m["unsettled"] += 1  # no outcome yet: neither a failure nor a landing
                continue
            if o["failed"]:
                kind = _classify_edit_error(o["error"] or "")
                if kind in NON_VERDICT_CLASSES:
                    m[kind] += 1  # the tool never gave a verdict: out of every other count
                    continue
            m["verdict_calls"] += 1
            if prev_failed_path is not None and path == prev_failed_path:
                m["retries"] += 1
            if o["failed"]:
                m["failed"] += 1
                m[kind] += 1
                prev_failed_path = path
                if isinstance(path, str):
                    pending[path] = pending.get(path, 0) + 1
            else:
                prev_failed_path = None
                if isinstance(path, str) and pending.get(path):
                    m["landed_after_failure"] += 1
                    m["failed_attempts_before_landing"] += pending.pop(path)
    for m in per.values():
        m.pop("_seen", None)
        total = m["old_text_chars"] + m["new_text_chars"]
        m["failure_share"] = m["failed"] / m["verdict_calls"] if m["verdict_calls"] else None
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
        "usage_rows_before_first_compaction_median": statistics.median(before) if before else None,
        "summary_completion_tokens_total": sum(
            c["summary_completion_tokens"] or 0 for s in with_c for c in s["compactions"]
        ),
        "compactions_without_summary_usage": sum(
            1 for s in with_c for c in s["compactions"] if c["summary_completion_tokens"] is None
        ),
    }


def _head(command) -> str:
    """The program and its first words, as run_command would split them."""
    if not isinstance(command, str):
        return ""
    try:
        words = shlex.split(command)
    except ValueError:
        words = command.split()
    return " ".join(words[:HEAD_WORDS])


def cycles_report(sessions, build_re) -> dict:
    rx = re.compile(build_re)
    total_calls = builds = failed_builds = cycles = in_cycles = 0
    sizes = []
    for s in sessions:
        calls = s["calls"]
        total_calls += len(calls)
        # every build/check call, counted once, whatever cycle it falls in
        for c in calls:
            if c["tool"] == "run_command" and rx.search(_head(c["input"].get("command"))):
                builds += 1
                if s["outcome"].get(c["id"], {}).get("failed"):
                    failed_builds += 1
        i = 0
        while i < len(calls):
            c = calls[i]
            head = _head(c["input"].get("command")) if c["tool"] == "run_command" else ""
            if not (head and rx.search(head)):
                i += 1
                continue
            if not s["outcome"].get(c["id"], {}).get("failed"):
                i += 1
                continue
            # a failed build/check: look ahead for the edit that answers it
            j = i + 1
            end = None
            while j < len(calls):
                d = calls[j]
                dhead = _head(d["input"].get("command")) if d["tool"] == "run_command" else ""
                if d["tool"] in EDIT_TOOLS:
                    end = j
                    break
                if (
                    dhead
                    and rx.search(dhead)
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
    print("== edit_file (issue #1356), grouped by the model that answered (else the override in force)")
    if not per:
        print("  no edit_file calls")
    for model, m in sorted(per.items()):
        print(f"  model {model}: {m['sessions']} session(s), {m['calls']} edit_file call(s)")
        print(
            f"    {m['verdict_calls']} with a tool verdict; failed {m['failed']} "
            f"({_pct(m['failure_share'])} of those): "
            f"stale_anchor {m['stale_anchor']}, old_text_not_found {m['not_found']}, "
            f"ambiguous {m['ambiguous']}, bad_args {m['bad_args']}, "
            f"path_refused {m['path_refused']}, file_unusable {m['file_unusable']}, "
            f"other {m['other']}"
        )
        print(
            f"    no verdict (not counted above): not_executed {m['not_executed']}, "
            f"cancelled {m['cancelled']}, interrupted {m['interrupted']}, "
            f"replay_denied {m['replay_denied']}, unsettled {m['unsettled']}"
        )
        print(
            f"    retried on the same path {m['retries']}; landed after an earlier failure on the "
            f"same path {m['landed_after_failure']} (after {m['failed_attempts_before_landing']} "
            "failed attempt(s))"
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
            f"  usage rows before the first compaction (median, only provider-reported "
            f"steps): {c['usage_rows_before_first_compaction_median']}; "
            f"{c['compactions_without_summary_usage']} compaction(s) without a usage row for the summary call"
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
    ap.add_argument(
        "paths",
        nargs="*",
        help=f"session directories or files (default: {DEFAULT_SESSIONS_DIR}, tole's "
        "default sessions dir under the current directory)",
    )
    ap.add_argument("--only", choices=("edit", "compaction", "cycles"))
    ap.add_argument("--build-re", default=DEFAULT_BUILD_RE)
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args(argv)
    try:
        re.compile(a.build_re)
    except re.error as e:
        print(f"ledger_stats: invalid --build-re: {e}", file=sys.stderr)
        return 2
    try:
        sessions = collect(a.paths or [DEFAULT_SESSIONS_DIR])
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
