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
