#!/usr/bin/env python3
"""Self-test for scripts/cora-verdict.py (#1590). Run by CI; also locally."""

import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name("cora-verdict.py")
spec = importlib.util.spec_from_file_location("cora_verdict", SCRIPT)
verdict = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(verdict)

START = '{"status":"started","mode":"review"}\n'
CALL = '{"status":"calling_llm","provider":"openai"}\n'
ANSWER = '{"status":"llm_response","chunk_index":0,"chunk_total":2}\n'
REFUSED = (
    '{"status":"error","message":"LLM API returned status 400: usage limits'
    ' SECRET","phase":"chunked_review"}\n'
)
DONE = '{"status":"complete","issues":0,"blocked":false}\n'
WARN = "\x1b[2m2026\x1b[0m WARN model rejected `temperature`; retrying\n"


def sarif(*texts):
    results = [{"level": "warning", "message": {"text": t}} for t in texts]
    return json.dumps({"runs": [{"results": results}]})


STAND_IN = sarif("Cora AI review could not complete — LLM API was unavailable")
HEAD = "## 🔍 Cora AI Code Review\n\n"


class Check(unittest.TestCase):
    def finished(self, log, result):
        self.assertEqual(verdict.reasons(log, result), [])

    def unfinished(self, log, result, *parts):
        why = verdict.reasons(log, result)
        self.assertEqual(len(why), len(parts), why)
        for got, part in zip(why, parts):
            self.assertIn(part, got)
        self.assertNotIn("SECRET", " ".join(why))

    def test_a_review_that_was_answered_is_finished(self):
        self.finished(START + CALL + ANSWER + DONE, sarif())
        self.finished(START + CALL + WARN + ANSWER + DONE, sarif())
        self.finished(START + CALL + ANSWER + DONE, sarif("a bug", "another"))
        self.finished(START + CALL + ANSWER + DONE, sarif("a bug"))

    def test_a_refused_request_is_not_hidden_by_the_last_event(self):
        log = START + CALL + CALL + REFUSED + ANSWER + DONE
        self.unfinished(log, sarif(), "1 review request(s) failed")
        self.unfinished(log, sarif("a bug"), "1 review request(s) failed")

    def test_an_error_that_cannot_be_read_is_not_skipped(self):
        for odd in ('{"status":"error","mess\n', "WARN retrying " + REFUSED):
            self.unfinished(START + odd + ANSWER + DONE, sarif(), "could not be read")
        # A line separator inside the message does not cut the event.
        log = START + REFUSED.replace("limits", "limits\u2028\x85") + DONE
        self.unfinished(log, sarif(), "1 review request(s) failed")

    def test_a_killed_review_is_unfinished(self):
        self.unfinished(START + CALL, STAND_IN, "stopped before", "could not complete")
        self.unfinished(START, "", "stopped before", "no readable result")
        self.unfinished(START + DONE + '{"status":"comp', sarif(), "not be read", "stopped before")

    def test_missing_or_odd_files_are_unfinished(self):
        self.unfinished("", "", "no progress events", "no readable result")
        for odd in ("[]", "{}", '{"runs":[]}', '{"runs":[{"results":[{}]}]}', "null"):
            self.unfinished(START + DONE, odd, "no readable result")


class Comment(unittest.TestCase):
    def test_a_clean_comment_becomes_incomplete(self):
        got = verdict.corrected(HEAD + verdict.CLEAN + "\n\n---\nfooter")
        self.assertNotIn("No issues found", got)
        self.assertEqual(got, HEAD + verdict.NOTE + "\n\n---\nfooter")

    def test_findings_stay_below_the_note(self):
        got = verdict.corrected(HEAD + "| Error | a bug |\n")
        self.assertTrue(got.startswith(HEAD + verdict.NOTE))
        self.assertIn("| Error | a bug |", got)

    def test_an_incomplete_comment_is_left_alone(self):
        for body in (HEAD + verdict.NOTE, HEAD + "⚠️ **Review could not complete.** x"):
            self.assertEqual(verdict.corrected(body), body)

    def test_a_finding_that_quotes_the_texts_changes_nothing(self):
        for quoted in (verdict.NOTE, verdict.CLEAN):
            got = verdict.corrected(HEAD + f"| Error | the text `{quoted}` |\n")
            self.assertTrue(got.startswith(HEAD + verdict.NOTE))
            self.assertIn(f"`{quoted}`", got)


class Command(unittest.TestCase):
    def run_script(self, *args, stdin=""):
        cmd = [sys.executable, "-I", str(SCRIPT), *args]
        return subprocess.run(cmd, input=stdin, capture_output=True, text=True)

    def test_exit_codes(self):
        with tempfile.TemporaryDirectory() as tmp:
            log, result = pathlib.Path(tmp, "log"), pathlib.Path(tmp, "sarif")
            log.write_text(START + DONE)
            result.write_text(sarif())
            done = self.run_script("check", str(log), str(result))
            self.assertEqual((done.returncode, done.stdout), (0, ""))
            log.write_text(START + REFUSED + DONE)
            done = self.run_script("check", str(log), str(result))
            self.assertEqual(done.returncode, 1)
            self.assertEqual(done.stdout, "1 review request(s) failed\n")
            log.write_text(START)
            result.write_text("")
            done = self.run_script("check", str(log), str(result))
            self.assertEqual(done.returncode, 3)
            log.write_text(START + CALL)
            done = self.run_script("check", str(log), str(result))
            self.assertEqual(done.returncode, 1)
            done = self.run_script("check", str(log) + "x", str(result))
            self.assertEqual(done.returncode, 1)
        self.assertEqual(self.run_script("comment", stdin="a").returncode, 0)
        self.assertEqual(self.run_script("check").returncode, 2)


if __name__ == "__main__":
    unittest.main()
