//! #1239: a turn that ends at the per-turn model-step cap (`MAX_STEPS`, 32) is
//! not the end of a `tole mission`. The REAL binary against a counting mock:
//! the mission continues while its own budgets allow, stops after
//! `turn_cap_trips` such turns in a row with a status that names the per-turn
//! cap, and a mission budget still ends it first.
//! Before each turn the cap is clamped to the steps the mission has left
//! under `--max-steps`, so a turn ends at that budget instead of running a
//! whole cap past it.

mod mission_harness;
use mission_harness::*;
use serde_json::json;

fn run_mission(tag: &str, finish_at: usize, poll: bool, max_steps: u64) -> Ran {
    let dir = TestDir::new(&format!("tole-mission-cap-{tag}"));
    let base = spawn_mock(finish_at, poll);
    run_in(&dir, &base, &["--max-steps", &max_steps.to_string()], None)
}

/// AC1 + AC5: a first turn that uses all 32 steps does not end the mission;
/// the second turn completes it.
#[test]
fn a_first_turn_at_the_step_cap_is_followed_by_a_completing_turn() {
    let r = run_mission("continue", TURN_CAP, false, 120);
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    assert_eq!(r.status(), "complete", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 2, "{}", r.out);
    assert_eq!(r.count("steps:"), TURN_CAP as u64 + 1, "{}", r.out);
    assert!(r.err.contains("32-step cap (1/3)"), "{}", r.err);
}

/// AC2 + AC4: a model that never finishes a turn is stopped after
/// `turn_cap_trips` capped turns in a row, with a status that names the cap
/// (not a mission budget), and the session stays a normal durable one.
#[test]
fn consecutive_capped_turns_stop_with_a_status_naming_the_turn_cap() {
    let r = run_mission("cap", usize::MAX, false, 200);
    assert_ne!(r.code, 0, "an unfinished mission exits nonzero: {}", r.out);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
    assert_eq!(r.count("steps:"), TRIPS * TURN_CAP as u64, "{}", r.out);
    assert!(r.err.contains("32-step cap (3/3)"), "{}", r.err);
}

/// AC3: a mission step budget below the per-turn cap clamps the turn, so the
/// mission ends as the budget (not as the cap) after the one turn that spent
/// exactly that many steps, not a step more.
#[test]
fn a_mission_step_budget_below_the_turn_cap_still_ends_the_mission() {
    let r = run_mission("budget", usize::MAX, false, 10);
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "exhausted_steps", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 1, "{}", r.out);
    assert_eq!(r.count("steps:"), 10, "{}", r.out);
    assert!(r.err.contains("10-step cap (1/3)"), "{}", r.err);
    assert!(r.err.contains("step budget exhausted (10/10)"), "{}", r.err);
}

/// AC3: with a 40-step budget a mission that needs two turns completes: the
/// first turn ends at the full cap (32), the second runs clamped to the 8
/// steps left and finishes within them.
#[test]
fn a_two_turn_mission_completes_under_a_budget_above_the_cap() {
    // The mock finishes on request 35: 32 in the first turn, 4 in the second.
    let r = run_mission("clamp", TURN_CAP + 3, false, 40);
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    assert_eq!(r.status(), "complete", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 2, "{}", r.out);
    assert_eq!(r.count("steps:"), 36, "{}", r.out);
    assert!(r.err.contains("32-step cap (1/3)"), "{}", r.err);
}

/// AC3: the clamp is per turn, from the steps left. With a 40-step budget a
/// model that never finishes spends 32 steps in the first turn and only the
/// 8 left in the second (not another 32), and the mission ends as the budget.
#[test]
fn a_later_turn_is_clamped_to_the_steps_the_mission_has_left() {
    let r = run_mission("clamp-left", usize::MAX, false, 40);
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "exhausted_steps", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 2, "{}", r.out);
    assert_eq!(r.count("steps:"), 40, "{}", r.out);
    assert!(r.err.contains("32-step cap (1/3)"), "{}", r.err);
    assert!(r.err.contains("8-step cap (2/3)"), "{}", r.err);
}

/// The mission budgets win over the cap count: with `--max-steps 96` the third
/// capped turn also spends the budget, and the mission says so.
#[test]
fn a_spent_mission_budget_is_reported_before_the_turn_cap() {
    let r = run_mission("budget-wins", usize::MAX, false, TRIPS * TURN_CAP as u64);
    assert_eq!(r.status(), "exhausted_steps", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
}

/// The poll budget (120 `job_poll`s in one turn, a model correctly waiting) also
/// settles a turn as `BudgetExhausted`, but it is not the step cap: the mission
/// stops as before (`stopped`), is not nudged to stop gathering information and
/// does not count toward `exhausted_turn_cap`.
#[cfg(feature = "shell-tools")] // `job_poll` is a shell tool: the bare profile has no such tool to call
#[test]
fn the_poll_budget_is_not_a_step_cap() {
    let r = run_mission("poll", usize::MAX, true, 500);
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "stopped", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 1, "{}", r.out);
    assert_eq!(r.count("steps:"), 120, "{}", r.out);
    assert!(!r.err.contains("step cap"), "{}", r.err);
    // #1494: the stop line says it is the poll limit, not a mission budget.
    assert!(
        r.err.contains("turn settled: BudgetExhausted (the poll limit: 120 polls in one turn; not --max-steps,"),
        "{}",
        r.err
    );
}

/// A turn that ends in a final answer resets the count: with the mock's script
/// 2 capped turns, a final answer without the marker, 2 more capped turns, then
/// the marker, the mission completes. Without the reset the fourth capped turn
/// would be the third in total, and it would end as `exhausted_turn_cap`.
#[test]
fn a_finished_turn_resets_the_capped_turn_count() {
    let two = 2 * TURN_CAP;
    let dir = TestDir::new("tole-mission-cap-reset");
    let base = spawn_script(1, move |n| match n {
        n if n < two || (two < n && n <= 2 * two) => todo(n),
        n if n == two => Reply::Final("Read everything, nothing written yet."),
        _ => DONE,
    });
    let r = run_in(&dir, &base, &["--max-steps", "200"], None);
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    assert_eq!(r.status(), "complete", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 6, "{}", r.out);
    assert!(r.err.contains("32-step cap (2/3)"), "{}", r.err);
    assert!(!r.err.contains("(3/3)"), "{}", r.err);
}

/// A spent token budget is reported as `exhausted_tokens` even when it
/// coincides with the third capped turn (100 tokens a step, 3 x 32 steps).
#[test]
fn a_spent_token_budget_is_reported_before_the_turn_cap() {
    let dir = TestDir::new("tole-mission-cap-tokens");
    let base = spawn_script(100, todo);
    let budget = (TRIPS * TURN_CAP as u64 * 100).to_string();
    let r = run_in(
        &dir,
        &base,
        &["--max-steps", "500", "--max-tokens", &budget],
        None,
    );
    assert_eq!(r.status(), "exhausted_tokens", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
}

/// The loop guard of a turn (the same call three times) is not a step cap: the
/// mission gets one continuation that names the call (#1539), and the second
/// trip with no progress between them ends it as `stopped`, never as a cap.
#[test]
fn the_loop_guard_still_ends_the_mission() {
    let dir = TestDir::new("tole-mission-cap-loop");
    let same = json!({"todos": [{"content": "again", "status": "in_progress"}]});
    let base = spawn_script(1, move |_| Reply::Tool("todo_write", same.clone()));
    let r = run_in(&dir, &base, &["--max-steps", "200"], None);
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "stopped", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 2, "{}", r.out);
    assert!(
        r.err
            .contains("loop guard: `todo_write` repeated 3 times; one more try"),
        "{}",
        r.err
    );
    assert!(r.err.contains("LoopDetected"), "{}", r.err);
    assert!(!r.err.contains("step cap"), "{}", r.err);
}

/// `--resume` after `exhausted_turn_cap`: the step budget counts the whole
/// session (96 steps already used), the capped-turn count starts again for the
/// new process, and a resumed mission still ends as `complete` when the model
/// finishes. A new `--max-steps` bounds the resumed run too.
#[test]
fn resume_after_the_turn_cap_is_bounded_by_the_session_budget() {
    let dir = TestDir::new("tole-mission-cap-resume");
    let first = run_in(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "200"],
        None,
    );
    assert_eq!(first.status(), "exhausted_turn_cap", "{}", first.out);
    assert_eq!(first.count("steps:"), TRIPS * TURN_CAP as u64);
    let id = first.session().to_string();

    // One more capped turn spends the 128-step budget: its own status, and
    // the count of this process is 1 of 3, not 4.
    let second = run_in(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "128"],
        Some(&id),
    );
    assert_eq!(second.session(), id, "{}", second.out);
    assert_eq!(
        second.status(),
        "exhausted_steps",
        "{}\n{}",
        second.out,
        second.err
    );
    assert_eq!(second.count("turns:"), 1, "{}", second.out);
    assert_eq!(
        second.count("steps:"),
        4 * TURN_CAP as u64,
        "{}",
        second.out
    );
    assert!(second.err.contains("32-step cap (1/3)"), "{}", second.err);

    // A model that finishes completes the resumed mission.
    let third = run_in(
        &dir,
        &spawn_mock(0, false),
        &["--max-steps", "200"],
        Some(&id),
    );
    assert_eq!(third.code, 0, "{}\n{}", third.out, third.err);
    assert_eq!(third.status(), "complete", "{}\n{}", third.out, third.err);
}
