#!/usr/bin/env python3
"""Tests of first_run_timing.py: no network, no install, a fake `tole`.

    python3 scripts/test_first_run_timing.py
"""

import contextlib
import io
import json
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

import first_run_timing as frt

# Stands in for `tole run`: asks the mock provider until it stops calling
# tools, then writes a session file and prints the answer.
FAKE_TOLE = f"""#!{sys.executable}
import json, os, pathlib, sys, urllib.request
if sys.argv[1] == "--version":
    print("tole 9.9.9"); sys.exit()
msgs = [{{"role": "user", "content": sys.argv[2]}}]
while True:
    req = urllib.request.Request(os.environ["TOLE_BASE_URL"] + "/chat/completions",
        json.dumps({{"messages": msgs}}).encode(), {{"Content-Type": "application/json"}})
    m = json.load(urllib.request.urlopen(req, timeout=5))["choices"][0]["message"]
    if not m.get("tool_calls") or "STOP_EARLY" in os.environ: break
    msgs.append({{"role": "tool", "content": "x"}})
if "NO_SESSION" not in os.environ:
    p = pathlib.Path(".tole/sessions"); p.mkdir(parents=True); (p / "s.jsonl").write_text("{{}}")
print("" if "NO_ANSWER" in os.environ else m["content"])
sys.exit(3 if "FAIL" in os.environ else 0)
"""


class CleanEnv(unittest.TestCase):
    def test_only_listed_variables_pass_and_homes_are_fresh(self):
        outer = {"PATH": "/bin", "HOME": "/nonexistent", "CARGO_HOME": "/real", "TOLE_API_KEY": "k",
                 "OPENAI_API_KEY": "k", "GITHUB_TOKEN": "t", "HTTPS_PROXY": "http://p"}
        env = frt.clean_env(outer, Path("/r"))
        self.assertEqual(env, {"PATH": "/bin", "HTTPS_PROXY": "http://p", "HOME": "/r/home", "CARGO_HOME": "/r/cargo"})


class InstallSteps(unittest.TestCase):
    def test_cargo_is_locked_and_pinned_only_on_request(self):
        self.assertEqual(frt.install_steps("cargo", None, "x86_64", Path("/b"))[0][1],
                         ["cargo", "install", "tole-cli", "--locked"])
        self.assertEqual(frt.install_steps("cargo", "1.2.3", "x86_64", Path("/b"))[0][1][-2:], ["--version", "1.2.3"])

    def test_the_archive_is_verified_before_it_is_unpacked(self):
        steps = frt.install_steps("release", "1.2.3", "aarch64", Path("/b"))
        self.assertEqual([n for n, _ in steps], ["download", "download_checksums", "verify", "unpack", "place"])
        self.assertTrue(steps[0][1][-1].endswith("/v1.2.3/tole-aarch64-unknown-linux-gnu-v1.2.3.tar.gz"))

    def test_release_needs_a_version_and_a_known_arch(self):
        for version, arch in ((None, "x86_64"), ("1.2.3", "riscv64")):
            with self.assertRaises(frt.TimingError):
                frt.install_steps("release", version, arch, Path("/b"))


class Turn(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.root = Path(d.name)
        self.tole = self.root / "tole"
        self.tole.write_text(FAKE_TOLE)
        self.tole.chmod(0o755)

    def turn(self, **env):
        work = self.root / "work"
        work.mkdir()
        return frt.first_turn(self.tole, work, {"PATH": "/usr/bin:/bin", **env}, 20)

    def test_a_successful_turn_is_timed(self):
        self.assertGreater(self.turn(), 0.0)

    def test_a_proxy_in_the_environment_does_not_get_the_mock_request(self):
        self.assertGreater(self.turn(http_proxy="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1"), 0.0)

    def test_a_turn_that_did_not_succeed_has_no_number(self):
        for flag in ("FAIL", "STOP_EARLY", "NO_ANSWER", "NO_SESSION"):
            with self.subTest(flag), self.assertRaises(frt.TimingError):
                try:
                    self.turn(**{flag: "1"})
                finally:
                    import shutil
                    shutil.rmtree(self.root / "work")

    def test_the_report_has_separate_phases_and_no_environment_value(self):
        def steps(_channel, _version, _arch, bindir):
            return [("place", ["install", "-m", "0755", str(self.tole), str(bindir / "tole")])]

        outer = {"PATH": "/usr/bin:/bin", "HTTPS_PROXY": "http://user:hunter2@127.0.0.1:1", "no_proxy": "*"}
        with mock.patch.object(frt, "install_steps", steps), mock.patch.dict("os.environ", outer, clear=True):
            r = frt.measure("release", "9.9.9", 20)
        self.assertEqual(r["binary"], "tole 9.9.9")
        self.assertEqual(set(r["phases_s"]), {"install", "first_turn", "total"})
        self.assertNotIn("hunter2", json.dumps(r))


class Report(unittest.TestCase):
    def test_an_unwritable_out_path_does_not_lose_the_numbers(self):
        out, err = io.StringIO(), io.StringIO()
        with tempfile.TemporaryDirectory() as d, mock.patch.object(frt, "measure", lambda *a: {"n": 1}), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = frt.main(["--channel", "cargo", "--out", f"{d}/missing/f.json"])
        self.assertEqual((code, json.loads(out.getvalue())), (1, {"n": 1}))
        self.assertIn("not written", err.getvalue())

    def test_a_host_without_os_release_is_unknown(self):
        with mock.patch.object(frt.platform, "freedesktop_os_release", side_effect=OSError):
            self.assertEqual(frt.os_name(), "unknown")

    def test_a_podman_container_counts_as_one(self):
        with mock.patch.object(frt.Path, "exists", lambda p: str(p) == "/run/.containerenv"):
            self.assertTrue(frt.in_container())
        with mock.patch.object(frt.Path, "exists", lambda p: False):
            self.assertFalse(frt.in_container())


class Errors(unittest.TestCase):
    def test_a_failing_command_does_not_print_the_proxy_or_the_key(self):
        env = {"PATH": "/usr/bin:/bin", "HTTPS_PROXY": "http://user:hunter2@p", "TOLE_API_KEY": "sekret"}
        with self.assertRaises(frt.TimingError) as e:
            frt.timed(["sh", "-c", 'echo "$HTTPS_PROXY $TOLE_API_KEY" >&2; exit 1'], Path("/"), env, 5)
        self.assertNotIn("hunter2", str(e.exception))
        self.assertNotIn("sekret", str(e.exception))

    def test_a_value_is_redacted_before_the_output_is_cut(self):
        env = {"PATH": "/usr/bin:/bin", "HTTPS_PROXY": "http://user:hunter2pass@p"}
        # 1500 characters from the end is inside the password.
        script = 'echo "$HTTPS_PROXY" >&2; head -c 1492 /dev/zero | tr "\\0" x >&2; exit 1'
        with self.assertRaises(frt.TimingError) as e:
            frt.timed(["sh", "-c", script], Path("/"), env, 5)
        self.assertNotIn("pass@", str(e.exception))

    def test_a_timeout_stops_the_children_of_the_command_too(self):
        with tempfile.TemporaryDirectory() as d:
            f = Path(d) / "f"
            script = '(while :; do echo x >> f; sleep 0.02; done) & wait'
            with self.assertRaisesRegex(frt.TimingError, "no exit in"):
                frt.timed(["sh", "-c", script], Path(d), {"PATH": "/usr/bin:/bin"}, 0.5)
            size = f.stat().st_size
            time.sleep(0.3)
            self.assertEqual(f.stat().st_size, size)


if __name__ == "__main__":
    unittest.main()
