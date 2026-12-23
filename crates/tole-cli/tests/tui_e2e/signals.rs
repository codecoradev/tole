//! #1544: SIGTERM or SIGHUP restores the terminal. A signal that arrives
//! while a turn waits on an approval ends the TUI (#1541 settles the turn,
//! denying the approval) and the drop guard writes the restore sequences.

use crate::mock::spawn_mock;
use crate::pty::{printed, workdir, Pty};

fn signalled_mid_approval(sig: &str) {
    let (url, dir) = (spawn_mock(), workdir());
    let mut t = Pty::spawn(&dir, &url);
    t.expect("effort:");
    t.send("write it\r");
    t.expect("create the file Makefile");
    let before = printed(&t).len();
    let status = std::process::Command::new("kill")
        .args([sig, &t.pid().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let code = t.wait_exit();
    assert!(
        code.is_some_and(|c| c != 0),
        "exits with an error: {code:?}"
    );
    let tail = printed(&t)[before..].to_string();
    // Bracketed paste off, kitty keyboard flags popped: the guard ran.
    assert!(tail.contains("\x1b[?2004l"), "{tail:?}");
    assert!(tail.contains("\x1b[<1u"), "{tail:?}");
    assert!(
        !dir.path().join("Makefile").exists(),
        "the write was denied"
    );
}

#[test]
fn sigterm_mid_approval_restores_the_terminal_and_denies() {
    signalled_mid_approval("-TERM");
}

#[test]
fn sighup_mid_approval_restores_the_terminal_and_denies() {
    signalled_mid_approval("-HUP");
}

/// A closed window (#1544 review): the master goes, the kernel hangs the pty
/// up. crossterm's reader then spins on the dead tty and never returns to
/// the loop, so the signal watcher ends the process after its grace time
/// instead of leaving it running forever. (Status 128 + SIGHUP then; when the
/// signal lands between two polls the loop sees it and exits with an error.) The approval
/// it was waiting on is never granted.
#[test]
fn a_closed_terminal_mid_approval_ends_tole_within_a_bounded_time() {
    let (url, dir) = (spawn_mock(), workdir());
    let mut t = Pty::spawn(&dir, &url);
    t.expect("effort:");
    t.send("write it\r");
    t.expect("create the file Makefile");
    t.hang_up();
    let code = t.exit_within(std::time::Duration::from_secs(15));
    assert!(
        code.flatten().is_some_and(|c| c != 0),
        "tole kept running: {code:?}"
    );
    assert!(
        !dir.path().join("Makefile").exists(),
        "the write was denied"
    );
}

/// A command that runs when the signal comes is waited for, past the watcher's
/// grace time: ending tole under it would orphan it (#1544 review).
#[test]
fn a_sigterm_waits_for_the_running_command() {
    let (url, dir) = (spawn_mock(), workdir());
    let mut t = Pty::spawn(&dir, &url);
    t.expect("effort:");
    t.send("longrun\r");
    t.expect("sleep");
    t.answer("y");
    std::thread::sleep(std::time::Duration::from_secs(1));
    let sent = std::time::Instant::now();
    let status = std::process::Command::new("kill")
        .args(["-TERM", &t.pid().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let code = t.exit_within(std::time::Duration::from_secs(25)).flatten();
    assert!(
        code.is_some_and(|c| c != 0 && c != 128 + libc::SIGTERM),
        "ended by the loop, not the watcher: {code:?}"
    );
    assert!(sent.elapsed() > std::time::Duration::from_secs(3));
}
