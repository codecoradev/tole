//! A past task opened from the sidebar, through the real `Pages` hook and the
//! real pump against a double that keeps the app's contract: a press on a row
//! the index lists as not live asks the serve to make it live once, the task
//! reads "resuming" until it has answered, a refusal leaves the history with
//! the reason, and nothing else ever asks.

mod common;

use common::{listed, paged, past, task_view, Handle, NOW};
use rune::accesskit::TreeUpdate;
use rune::{Env, Runtime};
use tole_desktop::driver::task::{LinkState as DriverLink, TaskView as DriverView};
use tole_desktop_model::strings::{task as words, StartProblem};
use tole_desktop_model::task::{LinkState, Phase, Resume, ResumeProblem, SendMode};
use tole_rune_app::host::{view, LiveHost};
use tole_rune_app::run;
use tole_rune_ui::Host;

/// A window whose index lists `p1` (past) and `l1` (live), and whose double
/// opens the tasks it is asked to.
fn with_index() -> (LiveHost, Handle) {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        let mut live = past("l1", NOW - 5_000);
        live.live = true;
        a.index = listed(vec![
            live,
            past("p1", NOW - 60_000),
            past("p2", NOW - 90_000),
        ]);
        a.open_adds = true;
        a.changed = true;
    }
    host.pump();
    (host, app)
}

fn press(host: &mut LiveHost, id: &str) {
    host.shell_mut().request_open(id);
    host.pump();
    host.pump();
}

/// The driver's view of a past task whose stream is not up (what a driver that
/// the serve refuses reads as): the history is there, nothing can be sent.
fn parked() -> DriverView {
    let mut v = task_view(Phase::Idle, Some("Old task"), DriverLink::Connecting);
    v.parked = true;
    v.status.send = SendMode::Disabled(Phase::Offline);
    v
}

/// The serve answered `resume`; the task has `driver` now (or none).
fn answered(app: &Handle, id: &str, resume: Resume, driver: Option<DriverView>) {
    let mut a = app.borrow_mut();
    a.resume_states.retain(|t| t.0 != id);
    if resume != Resume::None {
        a.resume_states.push((id.to_owned(), resume));
    }
    if let Some(t) = a.tasks.iter_mut().find(|t| t.0 == id) {
        t.1 = driver;
    }
    a.changed = true;
}

#[test]
fn a_listed_row_is_never_resumed_only_a_pressed_one() {
    let (mut host, app) = with_index();
    for _ in 0..5 {
        host.pump();
    }
    assert!(app.borrow().resumes.is_empty(), "listing asks nothing");
    assert!(app.borrow().opens.is_empty());
    press(&mut host, "p1");
    assert_eq!(app.borrow().resumes, ["p1"]);
}

#[test]
fn a_press_on_a_past_row_resumes_once_and_the_task_reads_resuming_with_nothing_to_send() {
    let (mut host, app) = with_index();
    press(&mut host, "p1");
    assert_eq!(app.borrow().opens, ["p1"], "opened once by the host");
    assert_eq!(app.borrow().resumes, ["p1"], "asked once");
    assert_eq!(host.shell().task.shown(), Some("p1"));
    let v = host.shell().task.view("p1").expect("a view").clone();
    assert!(v.resume.is_resuming());
    assert_eq!(v.link, LinkState::Connecting);
    assert!(
        !v.can_send("hello"),
        "nothing is sent while the serve is asked"
    );
    assert!(!v.status.can_stop);
    assert_eq!(words::status_line(&v), words::RESUMING_STATUS);
    // The pump goes on and the serve has not answered: still one, still waiting.
    for _ in 0..3 {
        host.pump();
    }
    assert_eq!(app.borrow().resumes, ["p1"]);
    assert!(host.shell().task.view("p1").unwrap().resume.is_resuming());
}

#[test]
fn a_second_press_on_the_open_tab_does_not_resume_again() {
    let (mut host, app) = with_index();
    press(&mut host, "p1");
    for _ in 0..2 {
        press(&mut host, "p1");
    }
    assert_eq!(
        app.borrow().opens,
        ["p1", "p1", "p1"],
        "every press reaches the app, which knows the task is open"
    );
    assert_eq!(app.borrow().resumes, ["p1"], "one resume for one open");
    answered(
        &app,
        "p1",
        Resume::None,
        Some(task_view(Phase::Idle, None, DriverLink::Live)),
    );
    press(&mut host, "p1");
    assert_eq!(app.borrow().resumes, ["p1"], "nor after it worked");
    // Closing the tab and pressing the row again is a new press.
    app.borrow_mut().close_removes = true;
    host.shell_mut().task.close("p1");
    host.pump();
    host.pump();
    press(&mut host, "p1");
    assert_eq!(app.borrow().resumes, ["p1", "p1"]);
}

#[test]
fn once_the_serve_has_made_it_live_the_task_takes_a_prompt() {
    let (mut host, app) = with_index();
    press(&mut host, "p1");
    answered(
        &app,
        "p1",
        Resume::None,
        Some(task_view(Phase::Idle, Some("Old task"), DriverLink::Live)),
    );
    host.pump();
    let v = host.shell().task.view("p1").expect("a view").clone();
    assert_eq!(v.resume, Resume::None);
    assert_eq!((v.link, v.status.send), (LinkState::Live, SendMode::Send));
    assert_eq!(host.shell().task.tab_title(0).as_deref(), Some("Old task"));
    host.shell_mut()
        .task
        .composer_mut("p1")
        .replace_text("Go on");
    assert!(host.shell_mut().task.enter("p1", false));
    host.pump();
    host.pump();
    let sent: Vec<_> = app.borrow().task_log.iter().map(|t| t.0.clone()).collect();
    assert_eq!(sent, ["p1"], "the prompt reached the task, once");
}

#[test]
fn a_refused_resume_leaves_the_history_and_says_why_for_each_problem() {
    for problem in [
        ResumeProblem::NotFound,
        ResumeProblem::Conflict,
        ResumeProblem::Full,
        ResumeProblem::Busy,
        ResumeProblem::Unreachable,
        ResumeProblem::Refused,
    ] {
        let (mut host, app) = with_index();
        press(&mut host, "p2");
        answered(&app, "p2", Resume::Failed(problem), Some(parked()));
        host.pump();
        let v = host.shell().task.view("p2").expect("a view").clone();
        assert_eq!(v.resume, Resume::Failed(problem), "{problem:?}");
        assert_eq!(v.title.as_deref(), Some("Old task"), "the history is read");
        assert!(
            !v.can_send("hello"),
            "no button that does nothing: {problem:?}"
        );
        assert_eq!(words::status_line(&v), words::RESUME_FAILED_STATUS);
        assert_eq!(app.borrow().resumes, ["p2"]);
        // A press on the open tab is not a retry.
        press(&mut host, "p2");
        assert_eq!(app.borrow().resumes, ["p2"], "{problem:?}: never a retry");
    }
}

#[test]
fn a_failure_is_not_told_for_a_task_whose_stream_is_up() {
    // The call gave up but the serve made it live: the stream shows it.
    let (mut host, app) = with_index();
    press(&mut host, "p1");
    let live = task_view(Phase::Idle, Some("Old task"), DriverLink::Live);
    answered(
        &app,
        "p1",
        Resume::Failed(ResumeProblem::Unreachable),
        Some(live),
    );
    host.pump();
    assert_eq!(host.shell().task.view("p1").unwrap().resume, Resume::None);
}

#[test]
fn a_live_row_and_a_row_nobody_listed_are_opened_without_a_resume() {
    let (mut host, app) = with_index();
    press(&mut host, "l1");
    press(&mut host, "made-a-moment-ago");
    assert_eq!(app.borrow().opens, ["l1", "made-a-moment-ago"]);
    assert!(app.borrow().resumes.is_empty());
    let said = |id: &str| host.shell().task.view(id).map(|v| v.resume);
    assert_eq!(said("l1"), Some(Resume::None));
    assert_eq!(said("made-a-moment-ago"), Some(Resume::None));
    assert!(app.borrow().resume_states.is_empty());
}

#[test]
fn a_past_row_the_app_refuses_to_open_shows_the_problem_and_resumes_nothing() {
    let (mut host, app) = with_index();
    for id in ["l1", "x1", "x2"] {
        press(&mut host, id);
    }
    press(&mut host, "p1");
    assert_eq!(
        host.shell().start_problem,
        Some(StartProblem::TooMany { max: 3 }),
        "the existing problem, in the model's words"
    );
    assert!(app.borrow().resumes.is_empty(), "the fourth asked nothing");
    assert_eq!(host.shell().task.open().len(), 3);
}

fn words_of(tree: &TreeUpdate) -> Vec<String> {
    let mut out = Vec::new();
    for (_, n) in &tree.nodes {
        out.extend(n.label().map(str::to_owned));
        out.extend(n.value().map(str::to_owned));
    }
    out
}

#[test]
fn the_window_draws_the_models_words_for_resuming_and_for_a_refusal() {
    let (host, app) = with_index();
    let mut rt = Runtime::new(host, view, (1200.0, 780.0), Env::new(true, 1.0));
    let poll = |rt: &mut Runtime<LiveHost>| {
        rt.update_if(|host, tx| run::poll(host, 0.0, tx));
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
    };
    poll(&mut rt);
    rt.update(|host, _| host.shell_mut().request_open("p1"));
    poll(&mut rt);
    poll(&mut rt);
    let said = words_of(&rt.accessibility_tree());
    for want in [words::RESUMING_STATUS, words::RESUMING_BODY] {
        assert!(said.iter().any(|w| w == want), "{want}: {said:?}");
    }
    answered(
        &app,
        "p1",
        Resume::Failed(ResumeProblem::Conflict),
        Some(parked()),
    );
    poll(&mut rt);
    let said = words_of(&rt.accessibility_tree());
    let problem = words::resume_problem(ResumeProblem::Conflict);
    for want in [words::RESUME_FAILED_STATUS, problem] {
        assert!(said.iter().any(|w| w == want), "{want}: {said:?}");
    }
    assert!(!said.iter().any(|w| w == words::RESUMING_STATUS));
}
