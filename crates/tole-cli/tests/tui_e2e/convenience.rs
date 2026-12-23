//! #1524 convenience wave on a pty: the transcript replay after `/fork`,
//! `/help`, the mid-turn note for a slash draft, the stopped-turn hint,
//! and the `@` listing rebuilt on every open.

use crate::mock::spawn_mock;
use crate::pty::{workdir, Pty};

/// `/fork` switches to a new session carrying the history: the tail of that
/// log is replayed into the transcript, and `/help` prints the table.
#[test]
fn a_fork_replays_the_log_tail_and_help_prints_the_table() {
    let (url, dir) = (spawn_mock(), workdir());
    let mut t = Pty::spawn(&dir, &url);
    t.expect("effort:"); // footer rendered

    t.send("hello\r");
    t.expect("STREAM-ANSWER");
    t.idle();

    t.send("/fork\r");
    t.expect("forked → ");
    t.expect("(replay: the last 2 line(s) of the session log)");
    t.expect("> hello");
    t.expect("STREAM-ANSWER");

    t.send("/help\r");
    t.expect("/model — pick the model, or /model <id>");
    t.expect("/help — print the command table into the transcript");
    t.expect("/quit — quit");

    t.send("/quit\r");
    assert_eq!(t.wait_exit(), Some(0));
}

/// Enter on a slash draft while a turn runs says why it did nothing; the
/// same draft (still in the editor) runs as a command once the turn is
/// over — Enter with the command menu open runs the highlighted command.
#[test]
fn a_slash_draft_mid_turn_is_ignored_with_one_note() {
    let (url, dir) = (spawn_mock(), workdir());
    let mut t = Pty::spawn(&dir, &url);
    t.expect("effort:");

    t.send("slow\r");
    t.expect("working");
    t.send("/help\r");
    t.expect("(commands are ignored mid-turn; Enter again when the turn ends)");
    t.send("\x1b"); // Esc cancels the turn
    t.expect("(turn cancelled)");

    // Idle again, the surviving /help draft opens the menu; Enter runs it.
    t.send("\r");
    t.expect("/model — pick the model, or /model <id>");

    t.send("/quit\r");
    assert_eq!(t.wait_exit(), Some(0));
}

/// A provider failure stops the turn with a note naming the way back:
/// Up recalls the failed prompt, Enter sends it again.
#[test]
fn a_stopped_turn_points_at_up_enter_resend() {
    let (url, dir) = (spawn_mock(), workdir());
    let mut t = Pty::spawn(&dir, &url);
    t.expect("effort:");

    t.send("fail\r");
    // The note carries the provider's 500 line, so it wraps: match unwrapped.
    t.expect_unwrapped("Up, Enter resends the last prompt");
    t.idle();

    // Up puts the failed prompt back; Enter runs it into the same failure.
    t.send("\x1b[A");
    t.send("\r");
    t.expect_unwrapped("Up, Enter resends the last prompt");
    t.idle();

    t.send("/quit\r");
    assert_eq!(t.wait_exit(), Some(0));
}

/// The `@` listing is rebuilt on every open: a file the agent created
/// mid-run is listed, though no panel was open when it appeared... the
/// panel WAS opened before the write (populating the old cache).
#[test]
fn the_at_panel_lists_files_created_mid_run() {
    let (url, dir) = (spawn_mock(), workdir());
    let mut t = Pty::spawn(&dir, &url);
    t.expect("effort:");

    // First open, before the file exists: caches the listing (pre-#1524).
    t.send("@");
    t.send("\x7f"); // Backspace removes the @ and closes the panel

    t.send("write it\r");
    t.expect("create the file Makefile");
    t.answer("y");
    t.expect("WROTE-OK");
    t.idle();

    // Reopened, the panel lists what exists now.
    t.send("@ma");
    t.expect("Makefile");

    t.send("\x7f\x7f\x7f");
    t.send("/quit\r");
    assert_eq!(t.wait_exit(), Some(0));
}
