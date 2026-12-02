//! The subprocess drain: a grandchild that keeps a pipe open must not hold up
//! the caller. Moved out of `src/subprocess.rs` (size guard, #1251); it only
//! uses the public API.

#![cfg(feature = "shell-tools")]

use std::process::Command;
use std::time::Duration;
use tole_core::subprocess::{run_with_timeout, SUBPROCESS_TIMEOUT};

#[test]
fn grandchild_holding_pipe_does_not_hang() {
    // `sh` exits at once; the backgrounded sleep inherits the pipe and
    // holds it for 30s. The old join-based drain blocked the agent for
    // that entire window; the drain grace returns in ~2s. Output that
    // has not fully arrived within the grace window is dropped — the
    // documented trade-off.
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg("echo started; sleep 30 &");
    let t0 = std::time::Instant::now();
    let out = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT).unwrap();
    assert!(out.status.success());
    assert!(
        t0.elapsed() < Duration::from_secs(15),
        "drain must not wait for the pipe-holding grandchild"
    );
    assert!(out.stdout.is_empty(), "unterminated stream is dropped");
}
