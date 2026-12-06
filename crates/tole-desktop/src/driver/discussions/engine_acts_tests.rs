//! The owner's calls: one send per press, one at a time, whatever comes back.

use tole_desktop_model::discussions::{
    ActionKind, ActionSlot, CallResult, EstimateSlot, Liveness, Problem, RawStarted, StartSlot,
};

use super::engine::{Act, Acted, Input};
use super::fixtures::*;

const OPEN: &str = "open";

fn started(of: &str) -> CallResult<RawStarted> {
    CallResult::Done(RawStarted { id: of.into() })
}

#[test]
fn a_start_is_sent_once_and_the_page_says_it_is_starting() {
    let mut t = T::known(&[], &[]);
    t.after(1_000);
    let req = request(Some("d-1"));
    let out = t.step(Input::Do(Act::Start(req.clone())));
    let (call, act) = act_of(&out).expect("one call");
    assert_eq!(act, Act::Start(req.clone()));
    assert_eq!(t.view().start, StartSlot::Starting(req.clone()));

    // The caller presses again, or sends the same request twice: nothing more.
    for _ in 0..3 {
        let again = t.step(Input::Do(Act::Start(req.clone())));
        assert!(act_of(&again).is_none(), "one press is one send");
    }
    let out = t.acted(call, Acted::Started(req, started("d-1")));
    assert_eq!(t.view().start, StartSlot::Started(id("d-1")));
    assert!(list_call(&out).is_some(), "the list is read at once");
    assert!(
        act_of(&t.after(120_000)).is_none(),
        "and never a retry on its own"
    );
}

#[test]
fn a_start_whose_answer_never_came_is_a_failure_to_word_and_is_not_sent_again() {
    let mut t = T::known(&[], &[]);
    let req = request(Some("d-1"));
    let out = t.step(Input::Do(Act::Start(req.clone())));
    let (call, _) = act_of(&out).unwrap();
    t.acted(call, Acted::Started(req.clone(), CallResult::Unreachable));
    assert_eq!(t.view().start, StartSlot::Failed(req, Problem::NotReached));
    assert!(act_of(&t.after(120_000)).is_none());
}

#[test]
fn an_id_the_serve_already_has_is_the_start_that_arrived() {
    let mut t = T::known(&[], &[]);
    let req = request(Some("d-1"));
    let out = t.step(Input::Do(Act::Start(req.clone())));
    let (call, _) = act_of(&out).unwrap();
    let taken = CallResult::Refused {
        status: 409,
        message: "discussion d-1 already has a contract".into(),
    };
    t.acted(call, Acted::Started(req, taken));
    assert_eq!(t.view().start, StartSlot::Started(id("d-1")));
}

#[test]
fn calls_run_one_at_a_time_in_the_order_they_were_pressed() {
    let mut t = T::known(&[], &[]);
    let est = request(None);
    let start = request(Some("d-2"));
    let out = t.step(Input::Do(Act::Estimate(est.clone())));
    let (first, _) = act_of(&out).expect("the estimate goes out");
    assert_eq!(t.view().estimate, EstimateSlot::Asking(est.clone()));

    let out = t.step(Input::Do(Act::Start(start.clone())));
    assert!(
        act_of(&out).is_none(),
        "the start waits for the call that is out"
    );
    assert_eq!(t.view().start, StartSlot::Starting(start.clone()));

    let raw = tole_desktop_model::discussions::RawEstimate::default();
    let out = t.acted(first, Acted::Estimated(est, CallResult::Done(raw)));
    let (second, act) = act_of(&out).expect("the start goes out when the slot is free");
    assert_eq!(act, Act::Start(start));
    assert_ne!(first, second);
    assert!(matches!(t.view().estimate, EstimateSlot::Ready(_)));
}

#[test]
fn an_answer_that_nothing_waits_for_changes_nothing() {
    let mut t = T::known(&[], &[]);
    let req = request(Some("d-1"));
    let out = t.step(Input::Do(Act::Start(req.clone())));
    let (call, _) = act_of(&out).unwrap();
    t.acted(call, Acted::Started(req.clone(), started("d-1")));
    // The same answer again (a repeat): it frees nothing and says nothing.
    let out = t.acted(call, Acted::Started(req, CallResult::Unreachable));
    assert!(!out.changed || t.view().start == StartSlot::Started(id("d-1")));
    assert_eq!(t.view().start, StartSlot::Started(id("d-1")));
}

#[test]
fn a_full_queue_is_a_failure_not_a_silent_drop() {
    let mut t = T::known(&[], &[]);
    let mut last = request(Some("d-last"));
    for i in 0..9 {
        let mut r = request(None);
        r.question = format!("Which {i}?");
        t.step(Input::Do(Act::Estimate(r)));
    }
    last.question = "one too many".into();
    t.step(Input::Do(Act::Estimate(last.clone())));
    assert_eq!(
        t.view().estimate,
        EstimateSlot::Failed(last, Problem::NotReached),
        "the press that does not fit says so"
    );
}

#[test]
fn a_stop_is_one_call_and_the_open_discussion_is_read_again_at_once() {
    let mut t = T::known(&[("a", OPEN)], &[]);
    t.open("a", OPEN, "running");
    let (stale, _) = t
        .next(6_000, |o| detail_call(o, "a"))
        .expect("a poll is out");

    let out = t.step(Input::Do(Act::Stop(id("a"))));
    let (call, act) = act_of(&out).expect("one call");
    assert_eq!(act, Act::Stop(id("a")));
    assert_eq!(
        t.view().action,
        ActionSlot::Working(ActionKind::Stop, id("a"))
    );
    assert!(
        act_of(&t.step(Input::Do(Act::Stop(id("a"))))).is_none(),
        "once"
    );

    let out = t.acted(call, Acted::Stopped(id("a"), CallResult::Done(())));
    assert_eq!(t.view().action, ActionSlot::Done(ActionKind::Stop, id("a")));
    assert!(list_call(&out).is_some(), "the list is read at once");

    // The poll that was out may have read before the stop: it is not applied.
    t.step(Input::Detail(
        stale,
        id("a"),
        Ok(detail_of("a", OPEN, "interrupted")),
    ));
    assert_eq!(
        t.view().shown_report().expect("a report").live,
        Liveness::Running,
        "the old read did not put its state under the stop"
    );
    let (fresh, _) = t
        .next(2_000, |o| detail_call(o, "a"))
        .expect("read at once");
    t.step(Input::Detail(
        fresh,
        id("a"),
        Ok(detail_of("a", "closed (escalate: stopped)", "closed")),
    ));
    assert_eq!(t.view().shown_report().unwrap().live, Liveness::Closed);
}

#[test]
fn a_refused_resume_is_said_and_the_serve_is_read_again() {
    let mut t = T::known(&[("a", OPEN)], &["a"]);
    t.open("a", OPEN, "interrupted");
    t.after(1_000);
    let out = t.step(Input::Do(Act::Resume(id("a"))));
    let (call, act) = act_of(&out).unwrap();
    assert_eq!(act, Act::Resume(id("a")));
    let refused = CallResult::Refused {
        status: 409,
        message: "this server runs in plan mode; a discussion spends".into(),
    };
    let out = t.acted(call, Acted::Resumed(id("a"), refused));
    assert_eq!(
        t.view().action,
        ActionSlot::Failed(ActionKind::Resume, id("a"), Problem::PlanMode)
    );
    assert!(detail_call(&out, "a").is_some(), "read again at once");
    assert!(act_of(&t.after(60_000)).is_none(), "no retry on its own");
}
