//! #1591: nothing typed or pasted before the plain approval prompt (`run`,
//! `chat`, `resume` without the TUI) answers it, with or without an `a` offer.
//! `write it` asks to write the guarded `Makefile`, which has no offer.

use crate::common::WorkDir;
use crate::mock::spawn_mock;
use crate::pty::{printed, workdir, Pty};
use std::time::{Duration, Instant};

/// `tole <args>` on a pty, with the built-in routine defaults off.
fn start(args: &[&str]) -> (WorkDir, Pty) {
    let (url, dir) = (spawn_mock(), workdir());
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let t = Pty::spawn_full(&dir, &url, &args, &[("TOLE_TRUST", "none")]);
    (dir, t)
}

/// The prompt is open and nothing has answered it.
fn still_asks(t: &mut Pty, dir: &WorkDir) {
    t.expect("allow? [y/N]");
    std::thread::sleep(Duration::from_millis(500));
    assert!(!printed(t).contains("WROTE-OK"), "{}", printed(t));
    assert!(!dir.join("Makefile").exists());
}

/// The run ended by itself (a hang is `None`), and not with success.
fn refused(t: &mut Pty) {
    let code = t.wait_exit();
    assert!(code.is_some_and(|c| c != 0), "{code:?}: {}", printed(t));
}

#[test]
fn a_typed_ahead_y_line_does_not_answer_a_prompt_without_an_offer() {
    let (dir, mut t) = start(&["run", "write it"]);
    t.send("y\ny\n");
    still_asks(&mut t, &dir);
    assert!(printed(&t).contains("dropped 2 line(s)"), "{}", printed(&t));
    // An answer typed at the prompt still works.
    t.send("y\n");
    t.expect("WROTE-OK");
    assert_eq!(t.wait_exit(), Some(0));
    assert!(dir.join("Makefile").exists());
}

#[test]
fn a_typed_ahead_y_without_enter_does_not_turn_enter_into_a_yes() {
    let (dir, mut t) = start(&["run", "write it"]);
    t.send("y");
    still_asks(&mut t, &dir);
    t.send("\n");
    refused(&mut t);
    assert!(!dir.join("Makefile").exists());
}

#[test]
fn the_rest_of_a_pasted_message_does_not_answer_in_chat() {
    let (dir, mut t) = start(&["chat"]);
    t.expect("you>");
    t.send("write it\ny\ny\n");
    still_asks(&mut t, &dir);
    t.send("n\n");
    t.expect("you>");
    assert!(!dir.join("Makefile").exists());
}

/// Without line mode the read of the message took the `y` lines too, where
/// nothing can drop them: the prompt denies.
#[cfg(target_os = "linux")]
#[test]
fn a_terminal_that_is_not_in_line_mode_denies() {
    let (dir, mut t) = start(&["chat"]);
    t.expect("you>");
    t.stty("-icanon");
    t.send("write it\ny\ny\n");
    t.expect("denied: the terminal is not in line mode");
    // The buffered lines are the next messages, answers to nothing.
    t.expect("you>");
    assert!(!dir.join("Makefile").exists());
}

#[test]
fn a_paste_that_is_still_arriving_does_not_answer() {
    // A machine that stalls for the quiet time (400 ms) makes a later line a
    // real answer: such a try shows nothing and is made again.
    for _ in 0..5 {
        let (dir, mut t) = start(&["run", "write it"]);
        t.expect("tool:  ");
        let shown = Instant::now();
        for _ in 0..3 {
            t.send("y\n");
            std::thread::sleep(Duration::from_millis(50));
        }
        if shown.elapsed() > Duration::from_millis(300) {
            continue;
        }
        still_asks(&mut t, &dir);
        t.send("\n");
        refused(&mut t);
        assert!(!dir.join("Makefile").exists());
        return;
    }
    panic!("the machine stalled at every try");
}

/// Lines closer together than the quiet time never let the question appear:
/// after 3 seconds the prompt denies.
#[test]
fn input_that_does_not_stop_denies() {
    // As above: a stall of the quiet time lets the question appear, which
    // proves nothing, so the try is made again.
    for _ in 0..5 {
        let (dir, mut t) = start(&["run", "write it"]);
        let (sent, mut last, mut gap) = (Instant::now(), Instant::now(), Duration::ZERO);
        while !printed(&t).contains("denied: ") && sent.elapsed() < Duration::from_secs(20) {
            gap = gap.max(last.elapsed());
            if gap > Duration::from_millis(300) {
                break;
            }
            last = Instant::now();
            t.send("y\n");
            std::thread::sleep(Duration::from_millis(50));
        }
        if gap > Duration::from_millis(300) {
            continue;
        }
        t.expect("denied: input kept arriving");
        refused(&mut t);
        assert!(!dir.join("Makefile").exists());
        return;
    }
    panic!("the machine stalled at every try");
}

/// More than the kernel's line buffer (4 KiB) holds: the rest flows in only
/// while the waiting lines are read.
#[test]
fn a_long_paste_does_not_answer() {
    let (dir, mut t) = start(&["run", "write it"]);
    t.send(&"y\n".repeat(6000));
    still_asks(&mut t, &dir);
    t.send("\n");
    refused(&mut t);
    assert!(!dir.join("Makefile").exists());
}

#[test]
fn a_denial_before_the_question_shows_the_request_and_says_why() {
    let (dir, mut t) = start(&["run", "write it"]);
    t.send("y\n\x04");
    refused(&mut t);
    let text = printed(&t);
    assert!(text.contains("tool:  write_file"), "{text}");
    assert!(text.contains("denied: end of input"), "{text}");
    assert!(!text.contains("allow? ["), "{text}");
    assert!(!dir.join("Makefile").exists());
}
