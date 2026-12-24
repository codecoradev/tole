//! #1591: nothing typed or pasted before the plain approval prompt (`run`,
//! `chat`, `resume` without the TUI) answers it, with or without an `a` offer.
//! `write it` asks to write the guarded `Makefile`, which has no offer.

use crate::common::WorkDir;
use crate::mock::spawn_mock;
use crate::pty::{printed, workdir, Pty};
use std::time::Duration;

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
    assert_ne!(t.wait_exit(), Some(0));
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

#[test]
fn a_paste_that_is_still_arriving_does_not_answer() {
    let (dir, mut t) = start(&["run", "write it"]);
    // The request is on the screen, the question is not yet.
    t.expect("input: ");
    for _ in 0..3 {
        t.send("y\n");
        std::thread::sleep(Duration::from_millis(50));
    }
    still_asks(&mut t, &dir);
    t.send("\n");
    assert_ne!(t.wait_exit(), Some(0));
    assert!(!dir.join("Makefile").exists());
}

#[test]
fn a_denial_before_the_question_shows_the_request_and_says_why() {
    let (dir, mut t) = start(&["run", "write it"]);
    t.send("y\n\x04");
    assert_ne!(t.wait_exit(), Some(0));
    let text = printed(&t);
    assert!(text.contains("tool:  write_file"), "{text}");
    assert!(text.contains("denied: end of input"), "{text}");
    assert!(!text.contains("allow? ["), "{text}");
    assert!(!dir.join("Makefile").exists());
}
