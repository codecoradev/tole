//! The line the home page says of the last try (`ShellModel::start_problem`):
//! a retry clears the old one at the press, a failed start's problem stays when
//! the app stops reporting it (until the next press or its cause is gone), and
//! what the app says now comes before it.

mod common;

use common::{paged, task_view, Handle};
use tole_desktop::driver::task::{LinkState as DriverLink, TaskView as DriverView};
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::task::Phase;
use tole_rune_app::host::LiveHost;
use tole_rune_ui::Host;

fn idle() -> DriverView {
    task_view(Phase::Idle, None, DriverLink::Live)
}

/// A paged host on a ready serve that makes task `s1`, slowly.
fn slow() -> (LiveHost, Handle) {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.new_ids = vec!["s1".into(), "s2".into(), "s3".into()];
        a.new_task_slow = true;
    }
    host.pump();
    assert!(host.shell().state.home().can_start);
    (host, app)
}

fn type_words(host: &mut LiveHost, words: &str) {
    host.shell_mut().home.words.replace_text(words);
}

#[test]
fn a_retry_clears_the_old_problem_at_the_press_and_shows_only_the_starting_note() {
    let (mut host, app) = slow();
    app.borrow_mut().new_task_answer = Some(StartProblem::Busy);
    type_words(&mut host, "Write a draft.");
    host.shell_mut().request_start();
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::Busy));
    app.borrow_mut().new_task_answer = None;
    host.shell_mut().request_start();
    // Before the host has looked at the app: the old problem is gone already,
    // so no frame says "Starting" beside it.
    assert!(host.shell().starting());
    assert_eq!(host.shell().start_problem, None);
    host.pump();
    assert!(host.shell().starting());
    assert_eq!(host.shell().start_problem, None);
}

#[test]
fn a_start_the_serve_failed_keeps_its_problem_when_the_app_stops_reporting_it() {
    let (mut host, app) = slow();
    type_words(&mut host, "Sort them.");
    host.shell_mut().request_start();
    host.pump();
    {
        let mut a = app.borrow_mut();
        a.new_task_answer = Some(StartProblem::ServeFailed);
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::ServeFailed));
    // The app forgets it (a later change reads no problem): the page still
    // says what happened to this press, until the next press.
    {
        let mut a = app.borrow_mut();
        a.new_task_answer = None;
        a.changed = true;
    }
    host.pump();
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::ServeFailed));
    host.shell_mut().request_start();
    host.pump();
    assert_eq!(host.shell().start_problem, None, "the next press clears it");
}

#[test]
fn what_the_app_says_now_comes_before_the_problem_a_failed_start_left() {
    let (mut host, app) = slow();
    type_words(&mut host, "Sort them.");
    host.shell_mut().request_start();
    host.pump();
    {
        let mut a = app.borrow_mut();
        a.new_task_answer = Some(StartProblem::ServeFailed);
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::ServeFailed));
    // A newer refusal from the app is the page's word, not the old one.
    let newer = Some(StartProblem::TooMany { max: 3 });
    {
        let mut a = app.borrow_mut();
        a.new_task_answer = newer;
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().start_problem, newer);
    // When the app has nothing to say again, the failed start's problem is
    // still what happened to the last press.
    {
        let mut a = app.borrow_mut();
        a.new_task_answer = None;
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::ServeFailed));
}

#[test]
fn a_refused_start_for_too_many_tasks_stays_while_they_are_open_and_goes_with_the_cause() {
    let (mut host, app) = slow();
    {
        let mut a = app.borrow_mut();
        a.tasks = ["a", "b", "c"]
            .iter()
            .map(|id| ((*id).to_owned(), Some(idle())))
            .collect();
        a.changed = true;
    }
    host.pump();
    type_words(&mut host, "One more thing.");
    host.shell_mut().request_start();
    host.pump();
    let too_many = Some(StartProblem::TooMany { max: 3 });
    assert_eq!(host.shell().start_problem, too_many);
    // The app no longer reports it, but all three tabs are still open.
    {
        let mut a = app.borrow_mut();
        a.new_task_answer = None;
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().start_problem, too_many);
    // A tab is closed: the cause is gone, and so is the notice.
    {
        let mut a = app.borrow_mut();
        a.tasks.pop();
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().start_problem, None);
}
