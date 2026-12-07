//! A press stays locked until the answer for THIS attempt, and the notes under
//! Start say only what is still true of the form on screen.

use super::tests::{estimate_for, id, page, start_request};
use super::*;
use crate::discussions::flow::{CallResult, Problem, RawStarted};
use crate::discussions::report::fixtures::raw;

/// A page with an open, running report of `which-layout`.
fn reporting() -> (DiscussionsPage, DiscussionId) {
    let mut p = page();
    let which = id("which-layout");
    p.press_row(&which);
    p.view.select(Some(which.clone()));
    p.view.report_loaded(raw("which-layout"));
    (p, which)
}

#[test]
fn a_stop_pressed_again_after_a_failed_stop_waits_for_its_own_answer() {
    let (mut p, which) = reporting();
    assert!(p.press_stop(10).is_some());
    let mut view = p.view.clone();
    view.action_answered(ActionKind::Stop, which.clone(), CallResult::Unreachable);
    p.adopt(view, 20);
    assert!(p.can_stop(), "a failed stop may be tried again");
    assert!(p.press_stop(30).is_some());
    // The driver has not shown the retry yet: the old failure still stands.
    p.adopt(p.view.clone(), 31);
    assert!(!p.can_stop(), "the old failure must not unlock the retry");
    assert!(p.press_stop(32).is_none(), "no second Stop goes out");
    // Its own answer, worded exactly like the old one, does unlock it.
    let mut view = p.view.clone();
    view.action_answered(ActionKind::Stop, which, CallResult::Unreachable);
    p.adopt(view, 40);
    assert!(p.can_stop());
}

#[test]
fn a_start_retried_after_a_failure_waits_for_its_own_answer() {
    let mut p = page();
    estimate_for(&mut p);
    let first = start_request(p.press_start(1_000));
    let mut view = p.view.clone();
    view.start_answered(first.clone(), CallResult::Unreachable);
    p.adopt(view, 2_000);
    let again = start_request(p.press_start(3_000));
    p.adopt(p.view.clone(), 3_001);
    assert!(
        p.is_sending(),
        "the first failure is not the retry's answer"
    );
    let mut view = p.view.clone();
    view.start_answered(again, CallResult::Unreachable);
    p.adopt(view, 4_000);
    assert!(!p.is_sending());
}

#[test]
fn a_timed_out_stop_says_so_and_is_not_a_start_note() {
    let (mut p, _) = reporting();
    p.press_stop(1_000);
    p.adopt(p.view.clone(), 1_001 + SEND_TIMEOUT_MS);
    assert_eq!(p.note, Some(Note::NoAnswerAction));
    assert!(p.form_notes().is_empty(), "{:?}", p.form_notes());
}

fn failed_estimate(p: &mut DiscussionsPage) {
    let request = p.form.request(&p.view.helpers).unwrap();
    let mut view = p.view.clone();
    view.estimate = EstimateSlot::answered(request, CallResult::Unreachable);
    p.adopt(view, 1);
}

#[test]
fn a_failed_cost_check_is_said_only_while_the_form_is_the_one_it_was_made_for() {
    let mut p = page();
    failed_estimate(&mut p);
    assert!(p.form_notes().iter().any(|n| n.contains("Could not check")));
    p.form.set_rounds(6);
    assert!(p.form_notes().is_empty(), "{:?}", p.form_notes());
}

#[test]
fn pressing_start_again_is_called_safe_only_while_the_same_id_is_sent() {
    let mut p = page();
    estimate_for(&mut p);
    let sent = start_request(p.press_start(1_000));
    let mut view = p.view.clone();
    view.start_answered(sent, CallResult::Unreachable);
    p.adopt(view, 2_000);
    let safe = |p: &DiscussionsPage| {
        p.form_notes()
            .iter()
            .any(|n| n.contains("starts at most once"))
    };
    assert!(matches!(
        p.view.start,
        StartSlot::Failed(_, Problem::NotReached)
    ));
    assert!(safe(&p), "the form is unchanged: the same id goes again");
    p.form.set_rounds(6);
    assert!(
        p.form_notes().is_empty(),
        "the old failure is not the new form's"
    );
    estimate_for(&mut p);
    assert!(!safe(&p));
    // Back to the form of the attempt: its id is kept, so it is safe again.
    p.form.set_rounds(4);
    assert!(safe(&p), "{:?}", p.form_notes());
}

#[test]
fn a_start_nobody_answered_is_called_safe_only_for_an_unchanged_form() {
    let mut p = page();
    estimate_for(&mut p);
    p.press_start(1_000);
    p.adopt(p.view.clone(), 1_001 + SEND_TIMEOUT_MS);
    let said = p.form_notes().join(" ");
    assert!(said.contains("did not hear back") && said.contains("starts at most once"));
    p.form.set_rounds(6);
    let said = p.form_notes().join(" ");
    assert!(said.contains("did not hear back"), "{said}");
    assert!(
        !said.contains("starts at most once"),
        "a new form gets a new id: {said}"
    );
}

#[test]
fn a_late_answer_of_an_earlier_start_neither_unlocks_the_second_nor_takes_the_form() {
    let mut p = page();
    estimate_for(&mut p);
    let first = start_request(p.press_start(1_000));
    // No answer in time: the lock is let go, the owner edits and starts again.
    p.adopt(p.view.clone(), 1_001 + SEND_TIMEOUT_MS);
    assert!(!p.is_sending());
    p.form.question = "Another question?".into();
    estimate_for(&mut p);
    let second_at = 2_000 + SEND_TIMEOUT_MS;
    let second = start_request(p.press_start(second_at));
    assert_ne!(first.id, second.id, "a new form names a new discussion");
    // The first start's answer comes in late.
    let mut view = p.view.clone();
    let named = first.id.clone().unwrap();
    view.start_answered(first, CallResult::Done(RawStarted { id: named }));
    assert!(p.adopt(view, second_at + 1).is_none(), "no report opens");
    assert!(p.is_sending(), "the second start is still on its way");
    assert_eq!(p.form.question, "Another question?", "the form is kept");
    assert_eq!(p.pane, Pane::New);
    assert!(
        p.press_start(second_at + 2).is_none(),
        "and nothing doubles"
    );
    // Its own answer then does finish it.
    let mut view = p.view.clone();
    let named = second.id.clone().unwrap();
    view.start_answered(second, CallResult::Done(RawStarted { id: named }));
    assert!(p.adopt(view, second_at + 3).is_some());
    assert!(!p.is_sending());
}

#[test]
fn a_cost_check_nobody_answered_is_let_go_and_says_so() {
    let mut p = page();
    assert!(p.press_estimate(1_000).is_some());
    assert_eq!(p.start_gate(), StartGate::Estimating);
    p.adopt(p.view.clone(), 1_000 + SEND_TIMEOUT_MS);
    assert_eq!(p.start_gate(), StartGate::Estimating, "not yet");
    p.adopt(p.view.clone(), 1_001 + SEND_TIMEOUT_MS);
    assert_eq!(p.start_gate(), StartGate::NeedsEstimate);
    assert_eq!(p.note, Some(Note::NoAnswerEstimate));
    assert!(
        p.form_notes().iter().any(|n| n.contains("cost check")),
        "{:?}",
        p.form_notes()
    );
    assert!(p.press_estimate(200_000).is_some(), "it can be asked again");
}

#[test]
fn a_start_note_is_not_said_beside_another_discussions_report() {
    let mut p = page();
    estimate_for(&mut p);
    p.press_start(1_000);
    // The owner opens a row while the start waits; the timeout comes later.
    let which = id("which-layout");
    p.press_row(&which);
    p.view.select(Some(which.clone()));
    p.view.report_loaded(raw("which-layout"));
    p.adopt(p.view.clone(), 1_001 + SEND_TIMEOUT_MS);
    assert_eq!(p.note, Some(Note::NoAnswer));
    assert_eq!(p.report_note(&which), None, "it is about a start");
    assert!(p
        .form_notes()
        .iter()
        .any(|n| n.contains("did not hear back")));
}

#[test]
fn a_stop_note_is_said_beside_its_own_report_only() {
    let (mut p, which) = reporting();
    let other = id("done-one");
    assert!(p.press_stop(1_000).is_some());
    p.adopt(p.view.clone(), 1_001 + SEND_TIMEOUT_MS);
    assert_eq!(p.report_note(&which), Some(Note::NoAnswerAction));
    assert_eq!(p.report_note(&other), None, "not under another report");
    assert!(p.form_notes().is_empty(), "{:?}", p.form_notes());
    // A press the app could not take is the same: about the discussion.
    let (mut p, which) = reporting();
    p.press_stop(1_000);
    p.call_refused(&DiscussionsCall::Stop(which.clone()));
    assert_eq!(p.report_note(&which), Some(Note::NotSent));
    assert_eq!(p.report_note(&other), None);
    assert!(p.form_notes().is_empty(), "{:?}", p.form_notes());
}
