//! The usage read for the side panel: when it is asked, how a missing report
//! or a failure is retried and given up, and that unknown stays unknown.

use tole_desktop_model::task::PanelUsage;

use super::calls::{Call, Lane, Reply};
use super::engine::usage::MAX_TRIES;
use super::fixtures::{finished, page, status, status_code, status_with_usage, user};
use super::sim::Sim;

fn manual() -> Sim {
    let mut sim = Sim::live();
    sim.manual_usage = true;
    sim
}

/// A turn that was sent and ended.
fn end_a_turn(sim: &mut Sim) {
    sim.prompt("tidy");
    sim.answer_prompt(Ok(finished()));
}

fn take_usage(sim: &mut Sim) -> u64 {
    match sim.take(Lane::Status) {
        Call::Usage { token } => token,
        _ => panic!("not a usage call"),
    }
}

fn usage_of(sim: &Sim) -> Option<PanelUsage> {
    sim.view().panel.usage
}

#[test]
fn a_task_that_was_never_used_reads_nothing_until_a_turn_ends() {
    let mut sim = manual();
    sim.advance(60_000);
    assert!(sim.none_pending(), "no turn, no read");
    assert_eq!(usage_of(&sim), None, "not read is not zero");
    end_a_turn(&mut sim);
    assert!(!sim.has(Lane::Status), "the serve is let go of first");
    sim.advance(300);
    let token = take_usage(&mut sim);
    sim.answer(Reply::Usage(token, Ok(status_with_usage(false))));
    let got = usage_of(&sim).expect("read");
    assert_eq!(got.prompt_tokens, Some(1_200));
    assert_eq!(got.context_permille, Some(250));
    sim.advance(120_000);
    assert!(sim.none_pending(), "one read per turn that ended");
}

#[test]
fn a_task_that_was_used_before_reads_once_after_its_history_is_in() {
    let mut sim = Sim::new(false);
    sim.manual_usage = true;
    sim.answer(Reply::Entries(0, Ok(page(vec![user(1, "a")], 0, false, 1))));
    assert!(!sim.has(Lane::Status), "after the settle wait");
    sim.advance(300);
    let token = take_usage(&mut sim);
    sim.answer(Reply::Usage(token, Ok(status_with_usage(false))));
    assert!(usage_of(&sim).is_some());
}

#[test]
fn a_status_with_no_report_is_asked_again_a_few_times_then_left_unknown() {
    let mut sim = manual();
    end_a_turn(&mut sim);
    sim.advance(300);
    let mut asked = 0;
    for step in 0..MAX_TRIES {
        let token = take_usage(&mut sim);
        asked += 1;
        sim.answer(Reply::Usage(token, Ok(status(true))));
        assert_eq!(usage_of(&sim), None, "a turn holds the session: unknown");
        if step + 1 < MAX_TRIES {
            sim.advance(1_000);
            assert!(!sim.has(Lane::Status), "the wait grows from two seconds");
            sim.advance(70_000);
        }
    }
    assert_eq!(asked, MAX_TRIES);
    sim.advance(3_600_000);
    assert!(sim.none_pending(), "left to the next turn's end");
    assert_eq!(usage_of(&sim), None);
}

#[test]
fn a_failed_read_is_asked_again_then_dropped_and_never_silent_zero() {
    let mut sim = manual();
    end_a_turn(&mut sim);
    sim.advance(300);
    for _ in 0..MAX_TRIES {
        let token = take_usage(&mut sim);
        sim.answer(Reply::Usage(token, Err(status_code(500))));
        sim.advance(70_000);
    }
    assert!(!sim.has(Lane::Status));
    assert_eq!(usage_of(&sim), None);
    // The next turn's end asks again.
    end_a_turn(&mut sim);
    sim.advance(300);
    let token = take_usage(&mut sim);
    sim.answer(Reply::Usage(token, Ok(status_with_usage(false))));
    assert!(usage_of(&sim).is_some());
}

#[test]
fn an_answer_for_an_older_reason_is_not_taken() {
    let mut sim = manual();
    end_a_turn(&mut sim);
    sim.advance(300);
    let old = take_usage(&mut sim);
    end_a_turn(&mut sim); // a newer reason while the read is out
    sim.answer(Reply::Usage(old, Ok(status_with_usage(false))));
    assert_eq!(usage_of(&sim), None, "the read of the newer reason follows");
    sim.advance(300);
    let token = take_usage(&mut sim);
    assert_ne!(token, old);
}

#[test]
fn a_status_answer_of_a_watcher_that_carries_a_report_is_kept() {
    let mut sim = manual();
    sim.prompt("tidy");
    sim.answer_prompt(Err(status_code(500)));
    sim.status_answer_with(status_with_usage(true));
    assert!(usage_of(&sim).is_some(), "whoever asked, the report counts");
}
