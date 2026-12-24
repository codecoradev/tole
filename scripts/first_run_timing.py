#!/usr/bin/env python3
"""Time a fresh install of tole and the first successful session turn (#921 B).

    scripts/first_run_timing.py --channel cargo   [--version X.Y.Z] [--out f.json]
    scripts/first_run_timing.py --channel release  --version X.Y.Z  [--out f.json]

Two phases, reported apart, in a throwaway HOME and CARGO_HOME:

  install     from the start of the first install command to `tole --version`
              answering. `cargo` runs `cargo install tole-cli --locked`;
              `release` runs the download, checksum and unpack commands of
              docs/vps-without-docker.md.
  first_turn  from there to the end of one successful `tole run` configured
              with the three README variables, no config file (and
              TOLE_STREAM=0, which the mock needs). The provider is
              bench/run.py's local mock and asks for one file read; an exit
              status other than 0, another number of provider requests, a
              missing answer or no session file is a failure.

Only machine time is measured: not a person typing, not getting a provider
key, not a real model's latency, and not installing the prerequisites (curl
and tar; a Rust toolchain and a C linker for `cargo`). The number is tracked,
not gated: it depends on the network and the CPU. For a clean machine run it
in a fresh container; a fresh HOME alone still shares the host's packages.
Needs Linux and Python 3.11+ (stdlib only). Nothing here runs in CI.
"""

from __future__ import annotations

import argparse
import datetime
import json
import os
import platform
import secrets
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench"))
import run as bench  # noqa: E402  (the mock provider and the machine facts)

RELEASES = "https://github.com/codecoradev/tole/releases/download"
ANSWER = "done"  # the final message of bench.MockProvider
# What the child may see of this shell: how to reach the network and the
# toolchain. Everything else (provider keys, tole settings) stays out, so the
# run shows the defaults and no secret can reach it.
PROXY = ("HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy")
KEEP = (
    "PATH", "LANG", "LC_ALL", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "CARGO_BUILD_JOBS",
    *PROXY, "NO_PROXY", "no_proxy",
    "SSL_CERT_FILE", "CURL_CA_BUNDLE", "CARGO_HTTP_CAINFO",
)


class TimingError(RuntimeError):
    """The install or the first turn did not succeed, so there is no number."""


def clean_env(outer: dict[str, str], root: Path) -> dict[str, str]:
    env = {k: outer[k] for k in KEEP if k in outer}
    # A rustup toolchain lives in the real home; only point at it, never at its cargo cache.
    rustup = Path(outer.get("HOME", "/nonexistent")) / ".rustup"
    if "RUSTUP_HOME" not in env and rustup.is_dir():
        env["RUSTUP_HOME"] = str(rustup)
    env.update(HOME=str(root / "home"), CARGO_HOME=str(root / "cargo"))
    return env


def install_steps(channel: str, version: str | None, arch: str, bindir: Path) -> list[tuple[str, list[str]]]:
    """(step name, argv) in the order the documentation gives them."""
    if channel == "cargo":
        pin = ["--version", version] if version else []
        return [("cargo_install", ["cargo", "install", "tole-cli", "--locked", *pin])]
    if not version:
        raise TimingError("the release channel needs --version: an exact release")
    if arch not in ("x86_64", "aarch64"):
        raise TimingError(f"no Linux release archive for {arch}")
    archive = f"tole-{arch}-unknown-linux-gnu-v{version}.tar.gz"
    base = f"{RELEASES}/v{version}"
    return [
        ("download", ["curl", "-fsSLO", f"{base}/{archive}"]),
        ("download_checksums", ["curl", "-fsSLO", f"{base}/checksums-sha256.txt"]),
        ("verify", ["sha256sum", "--check", "--ignore-missing", "checksums-sha256.txt"]),
        ("unpack", ["tar", "xzf", archive]),
        ("place", ["install", "-m", "0755", "tole", str(bindir / "tole")]),
    ]


def timed(argv: list[str], cwd: Path, env: dict[str, str], timeout: float) -> tuple[float, str]:
    """Run to a successful exit; return (seconds, stdout)."""
    t0 = time.perf_counter()
    try:
        p = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, text=True, errors="replace", start_new_session=True)
    except OSError as e:
        raise TimingError(f"{argv[0]} {argv[1]}: {type(e).__name__}") from e
    try:
        out, err = p.communicate(timeout=timeout)
    except BaseException as e:  # a timeout or Ctrl-C: cargo's own children must go too,
        os.killpg(p.pid, signal.SIGKILL)  # or they keep writing into the directory being removed
        p.communicate()
        if isinstance(e, subprocess.TimeoutExpired):
            raise TimingError(f"{argv[0]} {argv[1]}: no exit in {timeout:g} s") from e
        raise
    wall = time.perf_counter() - t0
    if p.returncode != 0:
        for name in ("TOLE_API_KEY", *PROXY):  # before the cut, which could split a value
            if env.get(name):  # a proxy URL can hold a password
                err = err.replace(env[name], f"<{name}>")
        raise TimingError(f"{argv[0]} {argv[1]} exited {p.returncode}: {err[-1500:]}")
    return wall, out


def first_turn(tole: Path, work: Path, env: dict[str, str], timeout: float = 120.0) -> float:
    """One `tole run` against the mock, checked to be a real, successful turn."""
    (work / "README.txt").write_text("first run fixture\n" * 20)
    mock = bench.MockProvider(1)
    try:
        # tole sends every request through a proxy it is given, loopback too.
        env = {k: v for k, v in env.items() if k not in PROXY}
        env = {**env, "TOLE_BASE_URL": mock.url, "TOLE_MODEL": "bench", "TOLE_API_KEY": secrets.token_urlsafe(24),
               "TOLE_STREAM": "0"}  # the mock answers in one piece, not as an event stream
        wall, out = timed([str(tole), "run", "read README.txt"], work, env, timeout)
        bench.check_round_trips(mock.requests, 1)
    except bench.HarnessError as e:
        raise TimingError(str(e)) from e
    finally:
        mock.close()
    if ANSWER not in out:
        raise TimingError("the turn ended without the provider's answer on stdout")
    if not list((work / ".tole" / "sessions").glob("*.jsonl")):
        raise TimingError("the turn left no session file under .tole/sessions")
    return wall


def os_name() -> str:
    try:
        return platform.freedesktop_os_release().get("PRETTY_NAME", "unknown")
    except OSError:  # a minimal image has no os-release file
        return "unknown"


def in_container() -> bool:
    """Docker's or Podman's marker file; another runtime may leave neither."""
    return any(Path(p).exists() for p in ("/.dockerenv", "/run/.containerenv"))


def measure(channel: str, version: str | None, timeout: float) -> dict:
    load = os.getloadavg()
    with tempfile.TemporaryDirectory(prefix="tole-first-run-") as d:
        root = Path(d)
        env = clean_env(dict(os.environ), root)
        bindir = root / "cargo" / "bin"
        dirs = {n: root / n for n in ("home", "download", "work")}
        for p in (*dirs.values(), bindir):
            p.mkdir(parents=True)
        tole = bindir / "tole"
        steps = {}
        t0 = time.perf_counter()
        for name, argv in install_steps(channel, version, platform.machine(), bindir):
            steps[name] = timed(argv, dirs["download"], env, timeout)[0]
        shown = timed([str(tole), "--version"], dirs["work"], env, 30)[1].strip()
        install = time.perf_counter() - t0
        turn = first_turn(tole, dirs["work"], env)
    return {
        "schema": 1,
        "kind": "first-run",
        "date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%MZ"),
        "channel": channel,
        "binary": shown,
        "platform": f"{platform.machine()}-{platform.system().lower()}",
        "os": os_name(),
        "container": in_container(),
        "cpu": bench._cpu_model(),
        "cpus": os.cpu_count(),
        "cargo_build_jobs": env.get("CARGO_BUILD_JOBS", "default"),
        "mem_total_mb": round(bench._mem_total_mb()),
        "load_avg_at_start": [round(x, 2) for x in load],
        "provider": "local mock",
        "phases_s": {"install": round(install, 3), "first_turn": round(turn, 3), "total": round(install + turn, 3)},
        "install_steps_s": {k: round(v, 3) for k, v in steps.items()},
    }


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--channel", required=True, choices=("cargo", "release"))
    ap.add_argument("--version", help="exact version without the v; required for the release channel")
    ap.add_argument("--timeout", type=float, default=3600.0, help="seconds allowed for one install command")
    ap.add_argument("--out", help="also write the JSON report here")
    a = ap.parse_args(argv)
    try:
        report = json.dumps(measure(a.channel, a.version, a.timeout), indent=2)
    except TimingError as e:
        print(f"first-run timing failed: {e}", file=sys.stderr)
        return 1
    # Printed first: a path that cannot be written must not cost the numbers.
    print(report, flush=True)
    if a.out:
        try:
            Path(a.out).write_text(report + "\n")
        except OSError as e:
            print(f"the report above was not written to {a.out}: {e.strerror}", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
