//! The open discussion: when it is read, how often, and what an answer for
//! another discussion, or a stale one, does.

use tole_desktop_model::Load;

use super::engine::Input;
use super::fixtures::*;

const OPEN: &str = "open";
const DONE: &str = "closed (report)";

#[test]
fn nothing_is_read_for_a_discussion_until_one_is_opened() {
    let mut t = T::known(&[("a", OPEN)], &[]);
    let out = t.after(40_000);
    assert!(detail_call(&out, "a").is_none());
    assert_eq!(t.view().report.load, Load::Idle);
}

#[test]
fn an_open_discussion_is_read_every_five_seconds_and_a_closed_one_every_thirty() {
    let mut t = T::known(&[("a", OPEN), ("b", DONE)], &[]);
    t.open("a", OPEN, "running");
    let v = t.view();
    assert_eq!(v.report.load, Load::Ready);
    assert_eq!(v.shown_report().expect("a report").id, id("a"));
    let (_, waited) = t.next(10_000, |o| detail_call(o, "a")).expect("a poll");
    assert_eq!(waited, 5_000);

    let mut t = T::known(&[("a", OPEN), ("b", DONE)], &[]);
    t.open("b", DONE, "closed");
    let (_, waited) = t.next(40_000, |o| detail_call(o, "b")).expect("a poll");
    assert_eq!(waited, 30_000);
}

#[test]
fn closing_the_report_stops_the_reads() {
    let mut t = T::known(&[("a", OPEN)], &[]);
    t.open("a", OPEN, "running");
    t.step(Input::Select(None));
    assert_eq!(t.view().report.load, Load::Idle);
    assert!(t.next(20_000, |o| detail_call(o, "a")).is_none());
}

#[test]
fn an_answer_for_a_discussion_that_is_no_longer_open_is_not_shown() {
    let mut t = T::known(&[("a", OPEN), ("b", OPEN)], &[]);
    let out = t.step(Input::Select(Some(id("a"))));
    let call_a = detail_call(&out, "a").expect("a read of a");
    t.step(Input::Select(Some(id("b"))));
    t.step(Input::Detail(
        call_a,
        id("a"),
        Ok(detail_of("a", OPEN, "running")),
    ));
    let v = t.view();
    assert_eq!(v.report.id, Some(id("b")));
    assert!(v.shown_report().is_none());
    assert_eq!(v.report.load, Load::Loading);
    let (call_b, _) = t.next(2_000, |o| detail_call(o, "b")).expect("b is read");
    t.step(Input::Detail(
        call_b,
        id("b"),
        Ok(detail_of("b", OPEN, "running")),
    ));
    assert_eq!(t.view().shown_report().expect("b").id, id("b"));
}

/// An answer for another id, or one the model cannot use, is a failed read,
/// whether or not a report was loaded before: the old one stays, marked, and
/// the read is retried soon (backoff, not the pace of a success).
#[test]
fn a_bad_answer_is_a_failed_read_with_or_without_a_report_before() {
    for (bad, loaded) in [("other", false), ("other", true), ("not an id", true)] {
        let mut t = T::known(&[("a", OPEN)], &[]);
        let call = if loaded {
            t.open("a", OPEN, "running");
            t.next(6_000, |o| detail_call(o, "a")).unwrap().0
        } else {
            detail_call(&t.step(Input::Select(Some(id("a")))), "a").unwrap()
        };
        t.step(Input::Detail(
            call,
            id("a"),
            Ok(detail_of(bad, OPEN, "running")),
        ));
        let v = t.view();
        assert!(
            matches!(v.report.load, Load::Failed(_)),
            "{bad}: {:?}",
            v.report.load
        );
        assert_eq!(
            v.shown_report().is_some(),
            loaded,
            "the last good read stays"
        );
        let (_, waited) = t.next(3_000, |o| detail_call(o, "a")).expect("a retry");
        assert_eq!(waited, 1_000, "{bad}: backoff, not a success's pace");
    }
}

#[test]
fn a_failed_read_keeps_the_last_report_marked_and_is_retried() {
    let mut t = T::known(&[("a", OPEN)], &[]);
    t.open("a", OPEN, "running");
    let (call, _) = t.next(6_000, |o| detail_call(o, "a")).unwrap();
    t.step(Input::Detail(
        call,
        id("a"),
        Err(status_error(404, "no such discussion")),
    ));
    let v = t.view();
    assert!(matches!(v.report.load, Load::Failed(_)));
    assert!(v.shown_report().is_some(), "the last read stays, marked");
    assert!(
        t.next(2_000, |o| detail_call(o, "a")).is_some(),
        "retried after a second"
    );
}
