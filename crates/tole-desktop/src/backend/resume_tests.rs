//! Making a past task live again through the backend: a press on a row the
//! index lists as not live asks the serve once, the task's driver waits for the
//! answer and then runs whatever it was, and nothing else ever asks.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tole_client::{EntriesPage, Error, SessionIndex, SessionOpened};
use tole_desktop_model::task::{Resume, ResumeProblem};

use super::fake::{restarting, running, FakeLink};
use super::resume::classify;
use super::rig::{cron_jobs, no_approvals, skills, tools, Rig};
use super::OpenRefused;
use crate::driver::fake::FakeApi;
use crate::driver::task::MAX_OPEN_TASKS;

fn opened(id: &str, flags: Value) -> SessionOpened {
    let mut v = json!({"sessionId": id});
    v.as_object_mut()
        .unwrap()
        .extend(flags.as_object().unwrap().clone());
    serde_json::from_value(v).expect("a reply")
}

fn resumed(id: &str) -> SessionOpened {
    opened(id, json!({"resumed": true, "alreadyLive": false}))
}

fn status(code: u16) -> Error {
    Error::Status {
        status: code,
        message: "the serve's words, which name /home/me/secret".into(),
        body: Value::Null,
    }
}

fn empty_page(session: &str) -> EntriesPage {
    serde_json::from_value(json!({
        "id": session, "entries": [], "nextAfter": 0, "hasMore": false, "lastSeq": 0
    }))
    .expect("a page")
}

/// An index page of these `(id, live)` sessions, newest first.
fn page(rows: &[(&str, bool)]) -> SessionIndex {
    let rows: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, (id, live))| {
            json!({"id": id, "name": null, "folder": "/w", "lastActivity": 10 - i,
                   "entries": 2, "turns": 1, "parent": null, "live": live, "busy": false})
        })
        .collect();
    serde_json::from_value(json!({
        "sessions": rows, "nextCursor": null, "skipped": 0, "scanTruncated": false
    }))
    .expect("an index page")
}

/// An api whose index lists `rows` and that has the history of `sessions`.
fn api_for(rows: &[(&str, bool)], sessions: &[&str]) -> Arc<FakeApi> {
    let api = FakeApi::new();
    api.reply_list(Ok(no_approvals()));
    api.reply_skills(Ok(skills(0)));
    api.reply_tools(Ok(tools(0)));
    api.reply_cron_jobs(Ok(cron_jobs()));
    api.reply_index(Ok(page(rows)));
    for s in sessions {
        api.reply_entries(Ok(empty_page(s)));
    }
    for _ in 0..4 {
        api.reply_list(Ok(no_approvals()));
    }
    api
}

/// A rig on a ready serve whose index has been read.
fn rig_with(api: &Arc<FakeApi>) -> (Rig, Arc<FakeLink>) {
    let link = FakeLink::ready();
    link.queue_api(api.clone());
    let rig = Rig::start(link.clone());
    rig.wait("the index is known", |b| b.session_index().index.has_rows());
    (rig, link)
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn a_press_on_a_past_row_asks_once_and_the_driver_starts_when_the_serve_has_answered() {
    let api = api_for(&[("p1", false)], &["p1"]);
    let answer = api.gate_reopen();
    let (rig, _link) = rig_with(&api);
    let b = rig.backend();
    b.open_past_task("p1").expect("opened");
    api.wait_reopens(1);
    // Open and counted, held: no driver reads or follows it yet.
    assert_eq!(rig.view().open_tasks, ["p1"]);
    assert_eq!(b.task_resume("p1"), Resume::Resuming);
    rig.advance(secs(2));
    assert!(
        b.task_view("p1").is_none(),
        "no driver while the serve is asked"
    );
    assert_eq!((api.entries_calls().len(), api.opens("p1")), (0, 0));
    answer.send(Ok(resumed("p1"))).unwrap();
    rig.wait_ticking("its driver", |b| b.task_view("p1").is_some());
    api.wait_opens("p1", 1);
    assert_eq!(b.task_resume("p1"), Resume::None);
    // A second press on the open tab, and a third, ask nothing.
    b.open_past_task("p1").expect("open already");
    b.open_past_task("p1").expect("open already");
    rig.advance(secs(2));
    assert_eq!(api.reopen_ids(), ["p1"]);
}

#[test]
fn every_refusal_ends_the_hold_names_its_problem_and_leaves_the_history_to_read() {
    let cases = [
        (Err(status(404)), ResumeProblem::NotFound),
        (Err(status(409)), ResumeProblem::Conflict),
        (Err(status(503)), ResumeProblem::Full),
        (Err(status(500)), ResumeProblem::Refused),
        (Err(status(400)), ResumeProblem::Refused),
        (
            Err(Error::Io(io::Error::from(io::ErrorKind::TimedOut))),
            ResumeProblem::Unreachable,
        ),
        // Another session than the one asked for.
        (Ok(resumed("other")), ResumeProblem::Refused),
    ];
    for (answer, problem) in cases {
        let api = api_for(&[("p1", false)], &["p1"]);
        api.reply_reopen(answer);
        let (rig, _link) = rig_with(&api);
        let b = rig.backend();
        b.open_past_task("p1").expect("opened");
        rig.wait("the answer", |b| !b.task_resume("p1").is_resuming());
        assert_eq!(b.task_resume("p1"), Resume::Failed(problem));
        // The history is read, and the stream is followed (and parked by its
        // own rule): the task is a task, only not one that can be continued.
        rig.wait_ticking("its driver", |b| b.task_view("p1").is_some());
        api.wait_entries(1);
        // Never a retry: not on its own, not on a press on the open tab.
        b.open_past_task("p1").expect("open already");
        rig.advance(secs(90));
        assert_eq!(api.reopen_ids(), ["p1"], "{problem:?}");
        assert_eq!(b.task_resume("p1"), Resume::Failed(problem));
    }
}

#[test]
fn a_call_that_panics_is_a_refusal_not_a_task_held_for_ever() {
    let api = api_for(&[("p1", false)], &["p1"]);
    api.panic_reopen();
    let (rig, _link) = rig_with(&api);
    rig.backend().open_past_task("p1").unwrap();
    rig.wait("the answer", |b| !b.task_resume("p1").is_resuming());
    assert_eq!(
        rig.backend().task_resume("p1"),
        Resume::Failed(ResumeProblem::Unreachable)
    );
    rig.wait_ticking("its driver", |b| b.task_view("p1").is_some());
}

#[test]
fn a_session_the_serve_says_is_live_already_is_a_success_and_one_the_index_says_is_live_is_not_asked(
) {
    let api = api_for(&[("p1", false), ("l1", true)], &["p1", "l1"]);
    api.reply_reopen(Ok(opened(
        "p1",
        json!({"resumed": false, "alreadyLive": true, "busy": true}),
    )));
    let (rig, _link) = rig_with(&api);
    let b = rig.backend();
    b.open_past_task("p1").unwrap();
    rig.wait("the answer", |b| !b.task_resume("p1").is_resuming());
    assert_eq!(b.task_resume("p1"), Resume::None, "alreadyLive is live");
    b.open_past_task("l1").unwrap();
    rig.wait_ticking("both drivers", |b| {
        b.task_view("p1").is_some() && b.task_view("l1").is_some()
    });
    assert_eq!(
        api.reopen_ids(),
        ["p1"],
        "a live row is followed, not resumed"
    );
    assert_eq!(b.task_resume("l1"), Resume::None);
}

#[test]
fn a_session_nobody_listed_is_opened_as_before_and_not_asked_about() {
    let api = api_for(&[("p1", false)], &["new"]);
    let (rig, _link) = rig_with(&api);
    rig.backend().open_past_task("new").unwrap();
    rig.wait_ticking("its driver", |b| b.task_view("new").is_some());
    rig.advance(secs(2));
    assert!(api.reopen_ids().is_empty());
    assert_eq!(rig.backend().task_resume("new"), Resume::None);
}

#[test]
fn an_id_outside_the_serves_rule_never_reaches_the_client() {
    let api = api_for(&[("p1", false)], &[]);
    let (rig, _link) = rig_with(&api);
    let hostile = [
        String::new(),
        "a/b".into(),
        "../x".into(),
        "a b".into(),
        "a\nb".into(),
        "é".into(),
        "x".repeat(65),
        "x".repeat(1 << 20),
    ];
    for id in &hostile {
        assert_eq!(
            rig.backend().open_past_task(id),
            Err(OpenRefused::InvalidId)
        );
    }
    rig.advance(secs(1));
    assert!(api.reopen_ids().is_empty());
    assert!(rig.view().open_tasks.is_empty());
}

#[test]
fn the_cap_of_open_tasks_holds_and_a_refused_press_leaves_nothing_held() {
    let ids: Vec<String> = (0..=MAX_OPEN_TASKS).map(|i| format!("p{i}")).collect();
    let rows: Vec<(&str, bool)> = ids.iter().map(|id| (id.as_str(), false)).collect();
    let api = api_for(&rows, &[]);
    for id in &ids[..MAX_OPEN_TASKS] {
        api.reply_reopen(Ok(resumed(id)));
    }
    let (rig, _link) = rig_with(&api);
    for id in &ids[..MAX_OPEN_TASKS] {
        rig.backend().open_past_task(id).expect("within the cap");
    }
    let last = &ids[MAX_OPEN_TASKS];
    assert_eq!(
        rig.backend().open_past_task(last),
        Err(OpenRefused::TooMany {
            max: MAX_OPEN_TASKS
        })
    );
    assert_eq!(rig.backend().task_resume(last), Resume::None);
    api.wait_reopens(MAX_OPEN_TASKS);
    rig.advance(secs(1));
    assert_eq!(
        api.reopen_ids().len(),
        MAX_OPEN_TASKS,
        "none for the refused"
    );
    // A place freed by a close is a place for a new press, which asks.
    assert!(rig.backend().close_task(&ids[0]));
    api.reply_reopen(Ok(resumed(last)));
    rig.backend().open_past_task(last).expect("a place is free");
    api.wait_reopens(MAX_OPEN_TASKS + 1);
}

#[test]
fn closing_a_task_while_the_serve_is_asked_drops_its_answer_and_a_new_press_asks_again() {
    let api = api_for(&[("p1", false)], &["p1"]);
    let first = api.gate_reopen();
    let second = api.gate_reopen();
    let (rig, _link) = rig_with(&api);
    let b = rig.backend();
    b.open_past_task("p1").unwrap();
    api.wait_reopens(1);
    assert!(b.close_task("p1"));
    assert_eq!(
        b.task_resume("p1"),
        Resume::None,
        "nothing is kept of a closed task"
    );
    b.open_past_task("p1").unwrap();
    api.wait_reopens(2);
    // The first call's answer is not the second press's.
    first.send(Err(status(404))).unwrap();
    rig.advance(secs(1));
    assert_eq!(b.task_resume("p1"), Resume::Resuming);
    assert!(b.task_view("p1").is_none());
    second.send(Ok(resumed("p1"))).unwrap();
    rig.wait_ticking("its driver", |b| b.task_view("p1").is_some());
    assert_eq!(b.task_resume("p1"), Resume::None);
}

#[test]
fn a_reconnect_never_asks_again_and_a_serve_replaced_during_the_call_is_not_a_success() {
    // The serve restarts after the task was resumed: its drivers are made
    // again, and nothing is asked without a new press.
    let first = api_for(&[("p1", false)], &["p1"]);
    first.reply_reopen(Ok(resumed("p1")));
    let second = api_for(&[("p1", false)], &["p1"]);
    let link = FakeLink::ready();
    link.queue_api(first.clone());
    link.queue_api(second.clone());
    let rig = Rig::start(link.clone());
    rig.wait("the index is known", |b| b.session_index().index.has_rows());
    rig.backend().open_past_task("p1").unwrap();
    rig.wait_ticking("its driver", |b| b.task_view("p1").is_some());
    link.set(restarting());
    link.set(running("2"));
    rig.wait_ticking("a new driver", |b| {
        b.task_view("p1").is_some_and(|v| v.driver != 0) && second.entries_calls().len() == 1
    });
    rig.advance(secs(90));
    assert_eq!(first.reopen_ids(), ["p1"]);
    assert!(second.reopen_ids().is_empty(), "no resume on a reconnect");
    assert_eq!(rig.backend().task_resume("p1"), Resume::None);

    // And a serve that was replaced while the call was out.
    let third = api_for(&[("p2", false)], &["p2"]);
    let gate = third.gate_reopen();
    let link = FakeLink::ready();
    link.queue_api(third.clone());
    link.queue_api(api_for(&[("p2", false)], &["p2"]));
    let rig = Rig::start(link.clone());
    rig.wait("the index is known", |b| b.session_index().index.has_rows());
    rig.backend().open_past_task("p2").unwrap();
    third.wait_reopens(1);
    link.set(restarting());
    link.set(running("2"));
    gate.send(Ok(resumed("p2"))).unwrap();
    rig.wait("the answer", |b| !b.task_resume("p2").is_resuming());
    assert_eq!(
        rig.backend().task_resume("p2"),
        Resume::Failed(ResumeProblem::Unreachable)
    );
}

#[test]
fn the_answer_of_the_serve_is_classified_by_its_status_and_never_by_its_words() {
    let id = "p1";
    assert_eq!(classify(Some(Ok(resumed(id))), id), Resume::None);
    assert_eq!(
        classify(Some(Ok(resumed("p2"))), id),
        Resume::Failed(ResumeProblem::Refused)
    );
    assert_eq!(
        classify(Some(Err(status(404))), id),
        Resume::Failed(ResumeProblem::NotFound)
    );
    assert_eq!(
        classify(None, id),
        Resume::Failed(ResumeProblem::Unreachable)
    );
    let down = Error::Connect(io::Error::from(io::ErrorKind::ConnectionRefused));
    assert_eq!(
        classify(Some(Err(down)), id),
        Resume::Failed(ResumeProblem::Unreachable)
    );
}
