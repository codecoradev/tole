//! #1539: a mission that works is not stopped by its turn patience. A capped
//! turn that wrote a file or completed a todo is not counted toward
//! `exhausted_turn_cap`, and the first loop trip gets one more try. The REAL
//! binary against a scripted provider; the budgets stay the hard bound.

mod mission_harness;
use mission_harness::*;
use serde_json::{json, Value};
use tole_core::storage::{JsonlStorage, Storage};

fn write(path: &str, n: usize) -> Reply {
    Reply::Tool(
        "write_file",
        json!({"path": path, "content": format!("v{n}")}),
    )
}

fn read(path: &str) -> Reply {
    Reply::Tool("read_file", json!({"path": path}))
}

fn ledger(dir: &TestDir, r: &Ran) -> JsonlStorage {
    let file = dir.join("sessions").join(format!("{}.jsonl", r.session()));
    JsonlStorage::open_read_only(file).unwrap()
}

/// The user messages of the session, the continuations included.
fn prompts(s: &JsonlStorage) -> Vec<String> {
    let user = |e: &&tole_core::entry::Entry| e.payload["role"] == json!("user");
    let text = |v: &Value| v["text"].as_str().unwrap_or_default().to_string();
    s.entries()
        .iter()
        .filter(user)
        .map(|e| text(&e.payload))
        .collect()
}

/// Five capped turns, each with one file write among its reads and todos: more
/// than the patience of three, and the mission goes on to complete.
#[test]
fn capped_turns_that_write_files_do_not_use_up_the_patience() {
    let dir = TestDir::new("tole-mission-progress-write");
    let base = spawn_script(1, |n| match n {
        n if n >= 5 * TURN_CAP => DONE,
        n if n % TURN_CAP == 7 => write("src.txt", n),
        n => todo(n),
    });
    let r = run_in(&dir, &base, &["--max-steps", "300"], None);
    assert_eq!(r.status(), "complete", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 6, "{}", r.out);
    let counted = "32-step cap (with progress, 0/3)";
    assert_eq!(r.err.matches(counted).count(), 5, "{}", r.err);
    assert!(
        r.out
            .contains("files written: 1 (src.txt)  commands run: 0"),
        "{}",
        r.out
    );
    let s = ledger(&dir, &r);
    let sum = s.get_register("fact", "mission").unwrap();
    let work = json!({"files_written": 1, "paths": ["src.txt"], "commands_run": 0});
    assert_eq!(sum["work"], work);
    assert_eq!(sum["tool_calls"]["write"], json!(5 * TURN_CAP));
}

/// Progress in the middle starts the count again; it does not switch it off.
#[test]
fn progress_resets_the_count_and_three_more_empty_turns_still_stop() {
    let dir = TestDir::new("tole-mission-progress-reset");
    let done = json!({"todos": [{"content": "a", "status": "completed"}]});
    let base = spawn_script(1, move |n| match n {
        n if n == 2 * TURN_CAP + 31 => Reply::Tool("todo_write", done.clone()),
        n => todo(n),
    });
    let r = run_in(&dir, &base, &["--max-steps", "500"], None);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 6, "{}", r.out);
    assert!(r.err.contains("cap (with progress, 0/3)"), "{}", r.err);
}

/// Refused edits, reads and commands are activity, not progress.
#[test]
fn refused_edits_are_not_progress() {
    let dir = TestDir::new("tole-mission-progress-refused");
    let base = spawn_script(1, |n| {
        let edit = json!({"path": "missing.txt", "old_hash": format!("{n:016x}"),
                          "old_text": "a", "new_text": "b"});
        match n % 2 {
            0 => Reply::Tool("edit_file", edit),
            _ => read(&format!("missing-{n}")),
        }
    });
    let r = run_in(&dir, &base, &["--max-steps", "500"], None);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
    assert!(!r.out.contains("files written"), "{}", r.out);
}

/// A mission that always makes progress is bounded by its budget.
#[test]
fn a_mission_with_progress_still_ends_at_its_step_budget() {
    let dir = TestDir::new("tole-mission-progress-budget");
    let base = spawn_script(1, |n| write("a.txt", n));
    let steps = 4 * TURN_CAP as u64 + 10;
    let r = run_in(&dir, &base, &["--max-steps", &steps.to_string()], None);
    assert_eq!(r.status(), "exhausted_steps", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("steps:"), steps, "{}", r.out);
}

/// The first loop trip is answered with a continuation that names the tool,
/// and the mission completes.
#[test]
fn a_mission_survives_its_first_loop_trip() {
    let dir = TestDir::new("tole-mission-loop-once");
    let base = spawn_script(1, |n| if n < 3 { read("missing") } else { DONE });
    let r = run_in(&dir, &base, &["--max-steps", "50"], None);
    assert_eq!(r.status(), "complete", "{}\n{}", r.out, r.err);
    let prompts = prompts(&ledger(&dir, &r));
    let nudge = prompts.last().unwrap();
    for want in ["`read_file`", "3 times in a row", "Re-read its target"] {
        assert!(nudge.contains(want), "{want}: {nudge}");
    }
}

/// Work between two trips earns another try; the third trip has none.
#[test]
fn progress_between_two_loop_trips_earns_another_try() {
    let dir = TestDir::new("tole-mission-loop-progress");
    let base = spawn_script(1, |n| match n {
        3 => write("a.txt", n),
        _ => read("missing"),
    });
    let r = run_in(&dir, &base, &["--max-steps", "100"], None);
    assert_eq!(r.status(), "stopped", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 3, "{}", r.out);
    assert_eq!(r.err.matches("one more try").count(), 2, "{}", r.err);
}

/// The same write three times is the loop itself: it earns nothing, although
/// its first two calls succeed.
#[test]
fn a_repeated_successful_write_is_not_progress_between_trips() {
    let dir = TestDir::new("tole-mission-loop-write");
    let base = spawn_script(1, |_| write("a.txt", 0));
    let r = run_in(&dir, &base, &["--max-steps", "100"], None);
    assert_eq!(r.status(), "stopped", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 2, "{}", r.out);
}

/// Identical polls trip the guard at the poll limit (120): that wait still
/// stops the mission at once.
#[cfg(feature = "shell-tools")]
#[test]
fn a_poll_limit_trip_gets_no_second_try() {
    let dir = TestDir::new("tole-mission-loop-poll");
    let base = spawn_script(1, |_| Reply::Tool("job_poll", json!({"job": "job-1"})));
    let r = run_in(&dir, &base, &["--max-steps", "500"], None);
    assert_eq!(r.status(), "stopped", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 1, "{}", r.out);
    assert_eq!(r.count("steps:"), 120, "{}", r.out);
}

/// #1518: `tole mission status ID` is the read-out, and `tole mission -- status`
/// starts a mission whose goal is the word itself.
#[test]
fn a_goal_that_is_the_word_status_works_after_a_double_dash() {
    let dir = TestDir::new("tole-mission-status-word");
    let r = run_args(&dir, &spawn_mock(0, false), &["--", "status"]);
    assert_eq!(r.status(), "complete", "{}\n{}", r.out, r.err);
    let goal = ledger(&dir, &r).get_register("fact", "mission").unwrap()["goal"].clone();
    assert_eq!(goal, json!("status"));
}

/// #1518: `--max-minutes` is the clock of one run: a resume starts at 0 of the
/// full N, so `+N` has nothing to extend and reads as plain N.
#[test]
fn a_resume_gets_the_full_minutes_again() {
    let dir = TestDir::new("tole-mission-minutes");
    let flags = ["--max-steps", "5", "--max-minutes", "7"];
    let first = run_in(&dir, &spawn_mock(usize::MAX, false), &flags, None);
    assert_eq!(first.status(), "exhausted_steps", "{}", first.err);
    let id = first.session().to_string();
    for minutes in ["7", "+7"] {
        let args = ["--max-steps", "+5", "--max-minutes", minutes];
        let again = run_in(&dir, &spawn_mock(0, false), &args, Some(&id));
        assert_eq!(again.status(), "complete", "{}", again.err);
        let full = "time 0/7 min (7 left, this run)";
        assert!(again.err.contains(full), "{minutes}: {}", again.err);
    }
}
