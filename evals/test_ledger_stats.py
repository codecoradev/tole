"""Tests for evals/ledger_stats.py (issues #1356, #1357, #1359).

Run: python3 evals/test_ledger_stats.py
"""

import io
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

from ledger_stats import (
    DEFAULT_BUILD_RE,
    collect,
    compaction_report,
    cycles_report,
    edit_report,
    main,
)


def intent(i, tool, inp, ts):
    return {"kind": "entry", "id": f"i{i}", "type": "intent", "timestamp": ts,
            "payload": {"tool": tool, "input": inp}}


def error(i, msg, ts):
    return {"kind": "entry", "id": f"e{i}", "parentId": f"i{i}", "type": "error",
            "timestamp": ts, "payload": {"error": msg, "ok": False}}


def result(i, ts, status=None, ok=True):
    out = {"status": status} if status is not None else {"x": 1}
    return {"kind": "entry", "id": f"r{i}", "parentId": f"i{i}", "type": "tool_result",
            "timestamp": ts, "payload": {"ok": ok, "output": out}}


def model(name):
    return {"kind": "register", "op": "set", "namespace": "fact", "key": "model", "value": name}


def edit(i, path, old, new, ts):
    return intent(i, "edit_file", {"path": path, "old_hash": "h", "old_text": old, "new_text": new}, ts)


def write_session(d, name, records, batch=False):
    lines = [json.dumps({"kind": "header", "id": name})]
    if batch:
        lines.append(json.dumps(records))  # one line holding an array of records
    else:
        lines += [json.dumps(r) for r in records]
    lines.append("not json")
    (Path(d) / f"{name}.jsonl").write_text("\n".join(lines))


class Edit(unittest.TestCase):
    def test_failures_reasons_retries_and_chars(self):
        with tempfile.TemporaryDirectory() as d:
            recs = [
                model("m1"),
                edit(1, "a.rs", "0123456789", "ab", 1),  # 10 old, 2 new
                error(1, "edit_file: old_text not found in a.rs. It may have moved", 2),
                edit(2, "a.rs", "0123456789", "ab", 3),  # retry on the same path, ok
                result(2, 4),
                edit(3, "b.rs", "xx", "yyyy", 5),
                error(3, "edit_file: old_text matches 2 times in b.rs. Make it unique", 6),
                edit(4, "c.rs", "x", "y", 7),
                error(4, "edit_file: stale anchor for c.rs: content hash is now 1", 8),
                edit(5, "d.rs", "x", "y", 9),
                error(5, "edit_file: missing 'path'", 10),
                intent(6, "read_file", {"path": "z"}, 11),  # ignored tool
            ]
            write_session(d, "s", recs)
            per = edit_report(collect([d]))
            m = per["m1"]
            self.assertEqual((m["calls"], m["failed"]), (5, 4))
            self.assertEqual(
                (m["not_found"], m["ambiguous"], m["stale_anchor"], m["bad_args"], m["other"]),
                (1, 1, 1, 1, 0),
            )
            self.assertEqual(m["retries"], 1)
            self.assertEqual((m["landed_after_failure"], m["failed_attempts_before_landing"]), (1, 1))
            self.assertEqual(m["old_text_chars"], 10 + 10 + 2 + 1 + 1)
            self.assertEqual(m["new_text_chars"], 2 + 2 + 4 + 1 + 1)
            self.assertAlmostEqual(m["failure_share"], 0.8)

    def test_landing_counts_failures_on_that_path_even_with_other_calls_between(self):
        with tempfile.TemporaryDirectory() as d:
            recs = [
                edit(1, "a.rs", "x", "y", 1),
                error(1, "edit_file: old_text not found in a.rs.", 2),
                edit(2, "b.rs", "x", "y", 3),  # another path in between
                result(2, 4),
                edit(3, "a.rs", "x", "y", 5),
                error(3, "edit_file: stale anchor for a.rs: content hash is now 1", 6),
                intent(4, "read_file", {"path": "a.rs"}, 7),
                result(4, 8),
                edit(5, "a.rs", "x", "y", 9),
                result(5, 10),  # lands after two failed attempts
                edit(6, "c.rs", "x", "y", 11),
                error(6, "edit_file: old_text not found in c.rs.", 12),  # never lands
            ]
            write_session(d, "s", recs)
            m = edit_report(collect([d]))["default (no override)"]
            self.assertEqual((m["calls"], m["failed"]), (5, 3))
            self.assertEqual((m["landed_after_failure"], m["failed_attempts_before_landing"]), (1, 2))

    def test_refusals_and_unusable_files_use_the_real_error_texts(self):
        # the texts file_tools.rs writes: refusal(), jailed(), execute()
        texts = [
            ("path_refused", "edit_file: path escapes the jail: ../x (use a path inside the workspace /w; --workspace <dir> widens it)"),
            ("path_refused", "edit_file: path is not inside the workspace (/w): /etc/x (use a path relative to /w, or an absolute path under it; --workspace <dir> widens it)"),
            ("path_refused", "edit_file: not found in jail: nope.rs"),
            ("path_refused", "edit_file: cannot resolve jail root: boom"),
            ("file_unusable", "edit_file: is a directory: dir"),
            ("file_unusable", "edit_file: stat /w/a.rs: Permission denied (os error 13)"),
            ("file_unusable", "edit_file: read /w/a.rs: stream did not contain valid UTF-8"),
            ("file_unusable", "edit_file: big.rs is 9999999 bytes (max 1048576)"),
            ("bad_args", "edit_file: missing 'old_hash' (read the file first)"),
            ("other", "something nobody has seen"),
        ]
        with tempfile.TemporaryDirectory() as d:
            recs = []
            for i, (_, text) in enumerate(texts, 1):
                recs += [edit(i, f"f{i}.rs", "x", "y", 2 * i), error(i, text, 2 * i + 1)]
            write_session(d, "s", recs)
            m = edit_report(collect([d]))["default (no override)"]
            for cls in ("path_refused", "file_unusable", "bad_args", "other"):
                self.assertEqual(m[cls], sum(1 for c, _ in texts if c == cls), cls)
            self.assertEqual(m["failed"], len(texts))

    def test_non_verdicts_stay_out_of_failures_retries_and_landing(self):
        # the texts turn/mod.rs and turn/settle.rs write for a call that never ran
        replay = " \u2014 the outcome is UNKNOWN: the effect may have run before the interruption; check state before retrying"
        texts = [
            ("not_executed", "not executed: an earlier call in this batch failed"),
            ("cancelled", "cancelled before execution"),
            ("interrupted", "interrupted: the process stopped before this call settled; it was not re-run" + replay),
            ("replay_denied", "replay denied: no fresh approval for a guarded effect" + replay),
            ("replay_denied", "replay denied by pre-hook: no" + replay),
        ]
        with tempfile.TemporaryDirectory() as d:
            recs = [
                edit(1, "a.rs", "0123456789", "ab", 1),
                error(1, "edit_file: old_text not found in a.rs.", 2),  # a real failure
            ]
            for i, (_, text) in enumerate(texts, 2):
                recs += [edit(i, "a.rs", "0123456789", "ab", 2 * i + 1), error(i, text, 2 * i + 2)]
            n = len(texts) + 2
            recs += [edit(n, "a.rs", "01234", "ab", 90), result(n, 91)]  # lands after ONE failure
            recs += [edit(n + 1, "z.rs", "x", "y", 92)]  # no outcome: unsettled
            write_session(d, "s", recs)
            m = edit_report(collect([d]))["default (no override)"]
            self.assertEqual(m["calls"], 1 + len(texts) + 1 + 1)
            for cls in ("not_executed", "cancelled", "interrupted", "replay_denied"):
                self.assertEqual(m[cls], sum(1 for c, _ in texts if c == cls), cls)
            self.assertEqual(m["unsettled"], 1)
            self.assertEqual((m["failed"], m["other"], m["not_found"]), (1, 0, 1))
            self.assertEqual(m["verdict_calls"], 2)
            self.assertAlmostEqual(m["failure_share"], 0.5)
            self.assertEqual(m["retries"], 1)  # the landing call follows the failed one; stubs do not count
            self.assertEqual((m["landed_after_failure"], m["failed_attempts_before_landing"]), (1, 1))
            self.assertEqual(m["old_text_chars"], 10 * (1 + len(texts)) + 5 + 1)  # their text was still written

    def test_error_text_is_kept_only_for_edit_calls_and_is_truncated(self):
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "s", [
                intent(1, "run_command", {"command": "x"}, 1), error(1, "boom " * 100, 2),
                edit(2, "a.rs", "x", "y", 3), error(2, "z" * 1000, 4),
            ])
            out = collect([d])[0]["outcome"]
            self.assertEqual(out["i1"]["error"], "")
            self.assertEqual(len(out["i2"]["error"]), 200)

    def test_no_edits_means_no_groups(self):
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "s", [intent(1, "read_file", {}, 1)])
            self.assertEqual(edit_report(collect([d])), {})

    def test_model_is_the_override_in_force_at_each_call(self):
        def unset():
            return {"kind": "register", "op": "delete", "namespace": "fact", "key": "model"}

        with tempfile.TemporaryDirectory() as d:
            recs = [
                edit(1, "a", "x", "y", 1), result(1, 2),   # no override yet
                model("m1"),
                edit(2, "a", "x", "y", 3), result(2, 4),   # m1
                model("m2"),
                edit(3, "a", "x", "y", 5), result(3, 6),   # switched to m2
                unset(),
                edit(4, "a", "x", "y", 7), result(4, 8),   # override removed
            ]
            write_session(d, "s", recs)
            per = edit_report(collect([d]))
            self.assertEqual(sorted(per), ["default (no override)", "m1", "m2"])
            self.assertEqual(per["default (no override)"]["calls"], 2)
            self.assertEqual((per["m1"]["calls"], per["m2"]["calls"]), (1, 1))

    def test_the_recorded_model_wins_and_an_older_row_falls_back_to_the_override(self):
        n = iter(range(1, 99))

        def step(i, entry="x", **usage):
            row = {"kind": "usage", "id": f"u{next(n)}", "entryId": entry, "usage": usage}
            return [row, edit(i, "a", "x", "y", i), result(i, i)] if i else [row]

        ran = lambda m: {"model": m, "provider": "api.example"}
        comp = {"kind": "entry", "id": "compaction-1", "type": "compaction", "timestamp": 9, "payload": {}}
        with tempfile.TemporaryDirectory() as d:
            recs = [
                *step(1, prompt_tokens=1, tole_model=ran("base")),  # a default model, no override
                *step(2, tole_model=ran("reserve")),  # no provider usage: still attributed
                model("picked"),
                *step(3, tole_model=ran("picked")),
                comp, *step(0, entry="compaction-1", tole_model=ran("summary")),
                *step(0, role="advisor", tole_model=ran("advisor")),
                edit(4, "a", "x", "y", 10), result(4, 11),  # neither row above is this turn's
                *step(5, prompt_tokens=1),  # an older binary: no field, the override again
                *step(6, tole_model={"model": 7}),  # a wrong type is not a model
                *step(7, tole_model="x"),
            ]
            write_session(d, "s", recs)
            write_session(d, "old", [*step(1, prompt_tokens=1)])
            per = edit_report(collect([d]))
        self.assertEqual(
            {m: v["calls"] for m, v in per.items()},
            {"base": 1, "reserve": 1, "picked": 5, "default (no override)": 1},
        )

    def test_a_result_with_ok_false_counts_as_a_failed_edit(self):
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "s", [edit(1, "a", "x", "y", 1), result(1, 2, ok=False)])
            m = edit_report(collect([d]))["default (no override)"]
            self.assertEqual((m["calls"], m["failed"], m["other"]), (1, 1, 1))


class Compaction(unittest.TestCase):
    def test_gap_share_and_sessions_without_compaction(self):
        with tempfile.TemporaryDirectory() as d:
            comp = {"kind": "entry", "id": "compaction-1", "type": "compaction", "timestamp": 4500,
                    "payload": {"summary": "s", "from_entry": "e", "compacted_entries": 7,
                                "prompt_tokens_before": 90000}}
            usage = {"kind": "usage", "id": "u", "entryId": "compaction-1",
                     "usage": {"prompt_tokens": 80000, "completion_tokens": 900}}
            recs = [
                {"kind": "usage", "id": "u0", "entryId": "x", "usage": {"prompt_tokens": 5}},
                {"kind": "usage", "id": "uw", "entryId": "x", "usage": {"tole_wire": {"b": 1}}},  # wire stats only: not a step
                intent(1, "read_file", {}, 1000),
                result(1, 1500),
                comp, usage,
                intent(2, "read_file", {}, 5000),
            ]
            write_session(d, "with", recs)
            write_session(d, "without", [intent(1, "read_file", {}, 1)])
            c = compaction_report(collect([d]))
            self.assertEqual((c["sessions"], c["sessions_with_compaction"], c["compactions"]), (2, 1, 1))
            self.assertEqual(c["gap_ms_median"], 3000)  # 4500 - 1500
            self.assertEqual(c["gap_ms_total"], 3000)
            self.assertAlmostEqual(c["gap_share_of_wall"], 3000 / 4000)
            self.assertEqual(c["summary_completion_tokens_total"], 900)
            self.assertEqual(c["usage_rows_before_first_compaction_median"], 1)
            self.assertEqual(c["compactions_without_summary_usage"], 0)

    def test_non_numeric_token_fields_do_not_crash(self):
        with tempfile.TemporaryDirectory() as d:
            comp = {"kind": "entry", "id": "compaction-1", "type": "compaction", "timestamp": 5,
                    "payload": {}}
            usage = {"kind": "usage", "id": "u", "entryId": "compaction-1",
                     "usage": {"prompt_tokens": "80000", "completion_tokens": "900"}}
            write_session(d, "s", [intent(1, "read_file", {}, 1), comp, usage])
            c = compaction_report(collect([d]))
            self.assertEqual(c["summary_completion_tokens_total"], 0)
            self.assertEqual(c["compactions_without_summary_usage"], 1)

    def test_none_when_nothing_compacted(self):
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "s", [intent(1, "read_file", {}, 1)])
            c = compaction_report(collect([d]))
            self.assertEqual(c["compactions"], 0)
            self.assertIsNone(c["gap_ms_median"])
            self.assertIsNone(c["gap_share_of_wall"])


class Cycles(unittest.TestCase):
    def cmd(self, i, command, ts):
        return intent(i, "run_command", {"command": command}, ts)

    def test_failed_build_to_next_edit_is_one_cycle(self):
        with tempfile.TemporaryDirectory() as d:
            recs = [
                self.cmd(1, "cargo check -p tole-core", 1), result(1, 2, status=101),  # failed
                intent(2, "read_file", {"path": "a"}, 3), result(2, 4),
                edit(3, "a.rs", "x", "y", 5), result(3, 6),                           # cycle = 3 calls
                self.cmd(4, "cargo check -p tole-core", 7), result(4, 8, status=0),   # ok
                self.cmd(5, "cargo test", 9), result(5, 10, status=1),                # failed
                self.cmd(6, "cargo test", 11), result(6, 12, status=0),               # ok before any edit
                self.cmd(7, "ls", 13), result(7, 14, status=0),                       # not a build
            ]
            write_session(d, "s", recs)
            c = cycles_report(collect([d]), DEFAULT_BUILD_RE)
            self.assertEqual(c["tool_calls"], 7)
            self.assertEqual(c["build_or_check_calls"], 4)
            self.assertEqual(c["failed_build_or_check_calls"], 2)
            self.assertEqual(c["cycles"], 1)
            self.assertEqual(c["calls_in_cycles"], 3)
            self.assertAlmostEqual(c["share_of_tool_calls"], 3 / 7)
            self.assertEqual(c["calls_per_cycle_median"], 3)

    def test_builds_inside_a_cycle_are_counted(self):
        with tempfile.TemporaryDirectory() as d:
            recs = [
                self.cmd(1, "cargo check", 1), result(1, 2, status=101),
                self.cmd(2, "cargo check", 3), result(2, 4, status=101),
                self.cmd(3, "cargo check", 5), result(3, 6, status=101),
                edit(4, "a", "x", "y", 7), result(4, 8),
            ]
            write_session(d, "s", recs)
            c = cycles_report(collect([d]), DEFAULT_BUILD_RE)
            self.assertEqual((c["build_or_check_calls"], c["failed_build_or_check_calls"]), (3, 3))
            self.assertEqual((c["cycles"], c["calls_in_cycles"]), (1, 4))

    def test_the_program_is_argv0_so_echo_and_commit_messages_are_not_builds(self):
        with tempfile.TemporaryDirectory() as d:
            recs = [
                self.cmd(1, "echo cargo test", 1), result(1, 2, status=1),
                self.cmd(2, 'git commit -m "make it so"', 3), result(2, 4, status=1),
                edit(3, "a", "x", "y", 5), result(3, 6),
            ]
            write_session(d, "s", recs)
            c = cycles_report(collect([d]), DEFAULT_BUILD_RE)
            self.assertEqual((c["build_or_check_calls"], c["cycles"]), (0, 0))

    def test_a_cycle_can_end_in_write_file(self):
        with tempfile.TemporaryDirectory() as d:
            recs = [
                self.cmd(1, "make", 1), result(1, 2, status=2),
                intent(2, "write_file", {"path": "a", "content": "z"}, 3), result(2, 4),
            ]
            write_session(d, "s", recs)
            c = cycles_report(collect([d]), DEFAULT_BUILD_RE)
            self.assertEqual((c["cycles"], c["calls_in_cycles"]), (1, 2))

    def test_build_error_entry_counts_as_failed_and_custom_pattern(self):
        with tempfile.TemporaryDirectory() as d:
            recs = [
                self.cmd(1, "./gradlew assemble", 1), error(1, "run_command: timed out", 2),
                edit(2, "a", "x", "y", 3), result(2, 4),
            ]
            write_session(d, "s", recs)
            s = collect([d])
            self.assertEqual(cycles_report(s, DEFAULT_BUILD_RE)["cycles"], 0)  # not a default build
            self.assertEqual(cycles_report(s, r"gradlew")["cycles"], 1)


class Shapes(unittest.TestCase):
    def test_wrong_shaped_records_are_skipped_not_fatal(self):
        bad = [
            {"kind": "entry", "type": "intent", "id": "i1", "payload": "a string"},
            {"kind": "entry", "type": "intent", "id": ["list"], "payload": {"tool": "edit_file", "input": ["x"]}},
            {"kind": "entry", "type": "error", "parentId": ["list"], "payload": {"error": 5}},
            {"kind": "entry", "type": "tool_result", "parentId": {"a": 1}, "payload": None},
            {"kind": "usage", "entryId": ["l"], "usage": "u"},
            {"kind": "register", "namespace": "fact", "key": "model", "value": 5},
            {"kind": "entry", "type": "compaction", "id": "c", "timestamp": "late", "payload": []},
        ]
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "s", bad)
            sessions = collect([d])
            self.assertEqual(len(sessions), 1)
            edit_report(sessions)
            compaction_report(sessions)
            cycles_report(sessions, DEFAULT_BUILD_RE)

    def test_a_directory_named_like_a_ledger_is_ignored(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "x.jsonl").mkdir()
            write_session(d, "real", [intent(1, "read_file", {}, 1)])
            self.assertEqual(len(collect([d])), 1)

    def test_an_invalid_build_pattern_is_an_error_not_a_traceback(self):
        from contextlib import redirect_stderr

        err = io.StringIO()
        with tempfile.TemporaryDirectory() as d, redirect_stderr(err):
            self.assertEqual(main([d, "--build-re", "("]), 2)
        self.assertIn("invalid --build-re", err.getvalue())


class Forks(unittest.TestCase):
    def test_a_fork_does_not_count_its_parents_entries_twice(self):
        parent = [model("m1"), edit(1, "a", "x", "y", 1), result(1, 2),
                  {"kind": "entry", "id": "fp", "type": "message", "timestamp": 3,
                   "payload": {"role": "assistant", "text": "done"}}]
        fork = [
            # copied lineage (same ids and timestamps), up to the fork point `fp`
            edit(1, "a", "x", "y", 1), result(1, 2),
            {"kind": "entry", "id": "fp", "type": "message", "timestamp": 3,
             "payload": {"role": "assistant", "text": "done"}},
            # the fork's own work
            edit(2, "b", "x", "y", 10), result(2, 11),
        ]
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "parent", parent)
            lines = [json.dumps({"kind": "header", "id": "fork",
                                 "forkedFrom": {"session": "parent", "entry": "fp"}})]
            lines += [json.dumps(r) for r in fork]
            (Path(d) / "fork.jsonl").write_text("\n".join(lines))
            sessions = collect([d])
            self.assertEqual(len(sessions), 2)
            total = sum(len([c for c in s["calls"] if c["tool"] == "edit_file"]) for s in sessions)
            self.assertEqual(total, 2)  # parent 1 + fork's own 1, not 3


class Streaming(unittest.TestCase):
    def test_torn_last_line_and_a_huge_line_do_not_break_the_scan(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "s.jsonl"
            recs = [json.dumps({"kind": "header", "id": "s"})]
            recs.append(json.dumps(edit(1, "a.rs", "x" * 3_000_000, "y", 1)))  # a 3 MB line
            recs.append(json.dumps(error(1, "edit_file: old_text not found in a.rs.", 2)))
            body = "\n".join(recs) + "\n" + '{"kind": "entry", "id": "i2", "type": "int'  # torn
            path.write_text(body)
            m = edit_report(collect([d]))["default (no override)"]
            self.assertEqual((m["calls"], m["failed"], m["old_text_chars"]), (1, 1, 3_000_000))

    def test_scan_keeps_lengths_not_file_bodies(self):
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "s", [edit(1, "a.rs", "x" * 1000, "yy", 1), result(1, 2)])
            (call,) = collect([d])[0]["calls"]
            self.assertEqual(call["input"], {"path": "a.rs", "old_text_len": 1000, "new_text_len": 2})

    def test_the_ledgers_are_not_modified(self):
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "s", [edit(1, "a.rs", "x", "y", 1), result(1, 2)])
            f = Path(d) / "s.jsonl"
            before = (f.read_bytes(), f.stat().st_mtime_ns, sorted(p.name for p in Path(d).iterdir()))
            with redirect_stdout(io.StringIO()):
                main([d])
            after = (f.read_bytes(), f.stat().st_mtime_ns, sorted(p.name for p in Path(d).iterdir()))
            self.assertEqual(before, after)

    def test_default_directory_is_tole_sessions_under_the_cwd(self):
        import os

        with tempfile.TemporaryDirectory() as d:
            sess = Path(d) / ".tole" / "sessions"
            sess.mkdir(parents=True)
            write_session(str(sess), "s", [edit(1, "a.rs", "x", "y", 1), result(1, 2)])
            old = os.getcwd()
            os.chdir(d)
            try:
                buf = io.StringIO()
                with redirect_stdout(buf):
                    self.assertEqual(main(["--json", "--only", "edit"]), 0)
            finally:
                os.chdir(old)
            self.assertEqual(json.loads(buf.getvalue())["edit"]["default (no override)"]["calls"], 1)


class Inputs(unittest.TestCase):
    def test_a_file_without_a_header_first_is_not_a_session(self):
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "real", [intent(1, "read_file", {}, 1)])
            (Path(d) / "other.jsonl").write_text(json.dumps(intent(1, "read_file", {}, 1)))
            # a header that is not the first record does not make a session
            (Path(d) / "late.jsonl").write_text(
                json.dumps(intent(1, "read_file", {}, 1)) + "\n" + json.dumps({"kind": "header"})
            )
            self.assertEqual(len(collect([d])), 1)

    def test_a_missing_path_is_an_error_not_a_traceback(self):
        err = io.StringIO()
        from contextlib import redirect_stderr

        with redirect_stderr(err):
            self.assertEqual(main(["/nonexistent/ledger-stats-test"]), 2)
        self.assertIn("no such file or directory", err.getvalue())


class Cli(unittest.TestCase):
    def test_batched_lines_bad_lines_and_json(self):
        with tempfile.TemporaryDirectory() as d:
            write_session(d, "s", [model("m"), edit(1, "a", "x", "y", 1), result(1, 2)], batch=True)
            buf = io.StringIO()
            with redirect_stdout(buf):
                self.assertEqual(main([d, "--json", "--only", "edit"]), 0)
            out = json.loads(buf.getvalue())
            self.assertEqual(out["sessions"], 1)
            self.assertEqual(out["edit"]["m"]["calls"], 1)
            self.assertNotIn("compaction", out)

    def test_text_output_with_data_runs_every_printer(self):
        with tempfile.TemporaryDirectory() as d:
            comp = lambda n, ts: {"kind": "entry", "id": f"compaction-{n}", "type": "compaction",
                                  "timestamp": ts, "payload": {"prompt_tokens_before": 9}}
            recs = [
                model("m1"), edit(1, "a", "xx", "yy", 1), error(1, "edit_file: old_text not found in a", 2),
                intent(2, "run_command", {"command": "cargo check"}, 3), result(2, 4, status=101),
                edit(3, "a", "xx", "yy", 5), result(3, 6),
                comp(1, 2000), comp(2, 4000),  # two compactions in one session
            ]
            write_session(d, "s", recs)
            buf = io.StringIO()
            with redirect_stdout(buf):
                self.assertEqual(main([d]), 0)
            text = buf.getvalue()
            for needle in ("model m1", "old_text_not_found 1", "2 compaction(s)", "1 cycle(s)"):
                self.assertIn(needle, text)

    def test_empty_directory_and_text_output(self):
        with tempfile.TemporaryDirectory() as d:
            buf = io.StringIO()
            with redirect_stdout(buf):
                self.assertEqual(main([d]), 0)
            text = buf.getvalue()
            self.assertIn("sessions scanned: 0", text)
            self.assertIn("== edit_file", text)
            self.assertIn("== compaction", text)
            self.assertIn("== compile-fix cycles", text)


if __name__ == "__main__":
    unittest.main()
