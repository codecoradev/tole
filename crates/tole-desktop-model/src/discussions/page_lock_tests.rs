//! A press stays locked until the answer for THIS attempt, and the notes under
//! Start say only what is still true of the form on screen.

use super::tests::{estimate_for, id, page, start_request};
use super::*;
use crate::discussions::flow::{CallResult, Problem};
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
