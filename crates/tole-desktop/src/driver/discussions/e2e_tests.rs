//! The driver end to end: real threads, the real model, a scripted [`FakeApi`]
//! and a [`ManualClock`], so no socket and no real sleep. Waits are on
//! conditions (a call arrived, the view changed), bounded in real time only so
//! that a broken driver fails a test instead of hanging it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tole_desktop_model::discussions::{
    ActionKind, ActionSlot, DiscussionsCall, EstimateSlot, Liveness, Problem, StartSlot,
};
use tole_desktop_model::{Badge, Load};

use super::fixtures::*;
use super::rig::{known, Rig, PATIENCE};
use crate::driver::fake::FakeApi;

const OPEN: &str = "open";
const DONE: &str = "closed (report)";

#[test]
fn the_view_is_not_loaded_until_the_answer_arrives() {
    let api = FakeApi::new();
    let gate = api.gate_discussions();
    api.reply_profiles(Ok(profiles_of(&["planner"])));
    let rig = Rig::start(api.clone());
    api.wait_discussions(1);
    let v = rig.handle.snapshot();
    assert_eq!(v.list.load, Load::Loading);
    assert!(v.list.rows.is_empty());
    assert_eq!(v.list.needs_you(), Badge::Unknown);
    assert!(rig.handle.is_running());

    gate.send(Ok(list_of(&[("a", DONE)]))).unwrap();
    let v = rig.until("known", |v| v.list.load == Load::Ready);
    assert_eq!(v.list.rows.len(), 1);
}

#[test]
fn a_panic_inside_a_call_is_that_calls_failure_and_the_read_is_tried_again() {
    let api = FakeApi::new();
    api.panic_discussions();
    api.reply_discussions(Ok(list_of(&[("a", DONE)])));
    api.reply_profiles(Ok(profiles_of(&["planner"])));
    let rig = Rig::start(api.clone());
    rig.until("failed", |v| matches!(v.list.load, Load::Failed(_)));
    assert!(rig.handle.is_running(), "the thread went on");
    rig.tick();
    rig.until("known", |v| v.list.load == Load::Ready);
}

#[test]
fn opening_a_discussion_reads_it_and_it_is_read_again_while_it_is_open() {
    let (api, rig) = known(&[("a", OPEN)]);
    // The open row is probed once, at once, and nothing is scripted for it.
    api.wait_discussion_reads(1);
    for _ in 0..3 {
        api.reply_discussion(Ok(detail_of("a", OPEN, "running")));
    }
    rig.send(DiscussionsCall::Select(Some(id("a"))));
    let v = rig.until("shown", |v| v.shown_report().is_some());
    assert_eq!(v.shown_report().unwrap().id, id("a"));
    api.wait_discussion_reads(2);
    rig.advance(Duration::from_secs(5));
    api.wait_discussion_reads(3);
    assert!(api.discussion_calls().iter().all(|c| c == "a"));
}

#[test]
fn one_press_of_start_is_one_post_with_its_own_id() {
    let (api, rig) = known(&[]);
    let held = api.gate_start();
    let req = request(Some("d-1"));
    // The caller sends the same request again and again while the first is out.
    for _ in 0..4 {
        rig.send(DiscussionsCall::Start(req.clone()));
    }
    api.wait_starts(1);
    assert!(matches!(
        rig.handle.snapshot().start,
        StartSlot::Starting(_)
    ));

    held.send(Ok(started_reply("d-1"))).unwrap();
    rig.until("started", |v| v.start == StartSlot::Started(id("d-1")));
    rig.sync("after-start");
    // The actor is free now and the dry run came last: a duplicate that had
    // been queued would be in the record before it.
    let calls = api.start_calls();
    assert_eq!(calls.len(), 1, "the serve hears it once");
    assert_eq!(calls[0].id.as_deref(), Some("d-1"));
    assert_eq!(calls[0].question, "Which layout?");
    assert_eq!(calls[0].max_rounds, Some(4));
    assert!(calls[0].files.is_empty());
}

#[test]
fn a_start_the_serve_never_answered_is_said_and_asking_again_with_the_same_id_is_safe() {
    let (api, rig) = known(&[]);
    api.reply_start(Err(crate::driver::fake::refused()));
    let req = request(Some("d-9"));
    rig.send(DiscussionsCall::Start(req.clone()));
    let v = rig.until("failed", |v| matches!(v.start, StartSlot::Failed(..)));
    assert_eq!(v.start, StartSlot::Failed(req.clone(), Problem::NotReached));
    rig.sync("lost");
    assert_eq!(api.start_calls().len(), 1, "not retried by the driver");

    // The owner presses again: the same id, so the serve can tell.
    api.reply_start(Err(status_error(
        409,
        "discussion d-9 already has a contract",
    )));
    rig.send(DiscussionsCall::Start(req));
    rig.until("started", |v| v.start == StartSlot::Started(id("d-9")));
    let calls = api.start_calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].id, calls[1].id);
}

#[test]
fn a_dry_run_writes_nothing_and_sets_the_estimate() {
    let (api, rig) = known(&[]);
    api.reply_estimate(Ok(estimate_reply()));
    let req = request(None);
    rig.send(DiscussionsCall::Estimate(req.clone()));
    let v = rig.until("ready", |v| matches!(v.estimate, EstimateSlot::Ready(_)));
    let EstimateSlot::Ready(e) = v.estimate else {
        panic!("ready")
    };
    assert_eq!((e.request, e.max_calls), (req, 8));
    assert!(api.start_calls().is_empty());
}

#[test]
fn stop_and_resume_are_one_call_each_and_the_serve_is_read_again() {
    let (api, rig) = known(&[("a", OPEN)]);
    // The open row is probed once, at once, and nothing is scripted for it.
    api.wait_discussion_reads(1);
    api.reply_discussion(Ok(detail_of("a", OPEN, "running")));
    rig.send(DiscussionsCall::Select(Some(id("a"))));
    rig.until("shown", |v| v.shown_report().is_some());
    let held = api.gate_stop();
    rig.send(DiscussionsCall::Stop(id("a")));
    rig.send(DiscussionsCall::Stop(id("a")));
    // A marker behind both stops: once it shows, the worker has seen the
    // second stop too (and dropped it), without leaving the open discussion.
    let mut marker = request(None);
    marker.question = "marker".into();
    rig.send(DiscussionsCall::Estimate(marker.clone()));
    rig.until("both stops seen", |v| {
        v.estimate == EstimateSlot::Asking(marker.clone())
    });
    api.wait_stops(1);
    // What the read after the stop finds (the probe of the row may take one).
    for _ in 0..2 {
        let closed = detail_of("a", "closed (escalate: stopped)", "closed");
        api.reply_discussion(Ok(closed));
    }
    held.send(Ok(stopped_reply("a"))).unwrap();
    rig.until("done", |v| {
        v.action == ActionSlot::Done(ActionKind::Stop, id("a"))
    });
    rig.advance(Duration::from_secs(1));
    // Reads so far: the row's probe, the open report, then after the stop the
    // probe of the stopped row and the open report once more.
    api.wait_discussion_reads(4);
    rig.until("the serve is read again", |v| {
        v.shown_report().is_some_and(|r| r.live == Liveness::Closed)
    });
    assert_eq!(api.stop_calls(), ["a"], "one press, one stop");

    api.reply_discussion_resume(Ok(resumed_reply("a")));
    rig.send(DiscussionsCall::Resume(id("a")));
    rig.until("resumed", |v| {
        v.action == ActionSlot::Done(ActionKind::Resume, id("a"))
    });
    assert_eq!(api.discussion_resume_calls(), ["a"]);
}

#[test]
fn shutdown_stops_every_thread_and_leaves_the_view_not_loaded() {
    let (_api, mut rig) = known(&[("a", DONE)]);
    let handle = rig.handle.clone();
    let report = rig
        .driver
        .take()
        .expect("running")
        .shutdown(Duration::from_secs(10));
    assert_eq!((report.joined, report.panicked, report.detached), (4, 0, 0));
    assert!(!handle.is_running());
    let v = handle.snapshot();
    assert!(v.list.rows.is_empty(), "not a stale list");
    assert_eq!(v.list.load, Load::Idle);
    assert!(handle.refresh().is_err(), "nobody to carry it out");
    assert!(handle
        .call(DiscussionsCall::Start(request(Some("d-1"))))
        .is_err());
}

#[test]
fn a_start_in_flight_at_shutdown_is_not_applied_afterwards() {
    let (api, mut rig) = known(&[]);
    let held = api.gate_start();
    rig.send(DiscussionsCall::Start(request(Some("d-1"))));
    api.wait_starts(1);
    let report = rig
        .driver
        .take()
        .expect("running")
        .shutdown(Duration::from_secs(2));
    assert_eq!(
        report.detached, 1,
        "the actor sits in a call nobody can cancel"
    );
    // The detached actor holds the api until its call returns: once it let
    // go, its answer has been delivered (to an inbox nobody reads) or dropped.
    let holding = Arc::strong_count(&api);
    held.send(Ok(started_reply("d-1"))).unwrap();
    let end = Instant::now() + PATIENCE;
    while Arc::strong_count(&api) >= holding {
        assert!(Instant::now() < end, "the actor finishes its call");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(rig.handle.snapshot().start, StartSlot::None);
}

#[test]
fn a_dropped_driver_stops_its_threads() {
    let (_api, mut rig) = known(&[]);
    let handle = rig.handle.clone();
    drop(rig.driver.take());
    assert!(!handle.is_running());
}
