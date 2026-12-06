//! "Start" on the home page through the real hook and the real pump against a
//! double: a press makes exactly one task, its words go to that task's own box
//! and are sent once when it can take them, a refused or failed start gives the
//! words back (never lost, never repeated), and the cap, a missing app and
//! hostile text change none of that.

mod common;

use common::{paged, task_view, Handle};
use rune::{Env, Runtime};
use tole_desktop::driver::task::{LinkState as DriverLink, TaskView as DriverView};
use tole_desktop::ui::TaskCall;
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::task::Phase;
use tole_desktop_model::{is_hidden_char, Action};
use tole_rune_app::host::{view, LiveHost};
use tole_rune_app::run;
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

fn the_box(host: &LiveHost) -> String {
    host.shell().home.words.text.clone()
}

/// The prompts and notes the app was given, in order.
fn sent(app: &Handle) -> Vec<(String, TaskCall)> {
    app.borrow()
        .task_log
        .iter()
        .filter(|(_, c)| matches!(c, TaskCall::Send(_) | TaskCall::Steer(_)))
        .cloned()
        .collect()
}

#[test]
fn a_press_makes_one_task_and_its_words_are_sent_once_when_it_can_take_them() {
    let (mut host, app) = slow();
    type_words(&mut host, "Sort the invoices by month.  \n");
    host.shell_mut().request_start();
    // A second press and Enter, while the serve has not answered, make no task.
    host.shell_mut().request_start();
    host.pump();
    host.shell_mut().submit_home();
    host.pump();
    assert_eq!(app.borrow().new_tasks.len(), 1, "one press, one task");
    assert!(host.shell().starting());
    assert_eq!(the_box(&host), "", "the words left the box with the press");

    // The serve answers; its driver is not up yet: the words wait in the new
    // task's own box, which has the area, and nothing was sent.
    app.borrow_mut().finish_new_task(None);
    host.pump();
    assert!(!host.shell().starting());
    assert_eq!(host.shell().task.shown(), Some("s1"));
    assert_eq!(
        host.shell().task.composer_text("s1"),
        Some("Sort the invoices by month.")
    );
    assert!(sent(&app).is_empty());
    assert_eq!(the_box(&host), "", "never in both places");

    // The driver says it can take a prompt: the words go out, once, on that
    // very pump, and the box is empty.
    {
        let mut a = app.borrow_mut();
        a.tasks[0].1 = Some(idle());
        a.changed = true;
    }
    host.pump();
    host.pump();
    host.pump();
    assert_eq!(
        sent(&app),
        [(
            "s1".to_owned(),
            TaskCall::Send("Sort the invoices by month.".to_owned())
        )]
    );
    assert_eq!(host.shell().task.composer_text("s1"), Some(""));
    assert!(!host.shell().task.first_pending("s1"));
}

#[test]
fn a_task_whose_driver_is_up_at_once_gets_its_words_in_the_same_pump() {
    let (mut host, app) = slow();
    type_words(&mut host, "Summarise the notes.");
    host.shell_mut().request_start();
    host.pump();
    app.borrow_mut().finish_new_task(Some(idle()));
    host.pump();
    assert_eq!(
        sent(&app),
        [(
            "s1".to_owned(),
            TaskCall::Send("Summarise the notes.".to_owned())
        )],
        "no later pump is needed to send it"
    );
    assert_eq!(the_box(&host), "");
}

#[test]
fn a_start_with_no_words_opens_an_empty_task_and_sends_nothing() {
    let (mut host, app) = slow();
    type_words(&mut host, "  \n ");
    host.shell_mut().request_start();
    host.pump();
    app.borrow_mut().finish_new_task(Some(idle()));
    host.pump();
    host.pump();
    assert_eq!(host.shell().task.shown(), Some("s1"));
    assert!(sent(&app).is_empty());
    assert!(!host.shell().starting());
}

#[test]
fn the_start_goes_to_the_folder_selected_and_the_words_follow_that_task() {
    let (mut host, app) = slow();
    let folder = host.shell().state.folders[0].id;
    host.shell_mut()
        .dispatch(Action::SelectFolder(Some(folder)));
    type_words(&mut host, "Tidy it.");
    host.shell_mut().request_start();
    host.pump();
    assert_eq!(app.borrow().new_tasks, [Some("/w/Invoices".to_owned())]);
}

#[test]
fn a_task_the_owner_opens_meanwhile_is_not_taken_for_the_one_being_made() {
    let (mut host, app) = slow();
    app.borrow_mut().tasks = vec![("old".into(), Some(idle()))];
    app.borrow_mut().changed = true;
    host.pump();
    type_words(&mut host, "First words");
    host.shell_mut().request_start();
    host.pump();
    // The owner presses a row of the sidebar before the serve answers.
    host.shell_mut().request_open("other");
    app.borrow_mut().tasks.push(("other".into(), Some(idle())));
    app.borrow_mut().changed = true;
    host.pump();
    assert!(host.shell().starting(), "that was not the new task");
    assert!(host.shell().task.composer_text("other") == Some(""));
    app.borrow_mut().finish_new_task(Some(idle()));
    host.pump();
    assert_eq!(
        sent(&app),
        [("s1".to_owned(), TaskCall::Send("First words".to_owned()))]
    );
}

#[test]
fn a_refused_start_gives_the_words_back_once_and_says_why() {
    let (mut host, app) = slow();
    app.borrow_mut().new_task_answer = Some(StartProblem::Busy);
    type_words(&mut host, "Write a draft.");
    host.shell_mut().request_start();
    host.pump();
    host.pump();
    assert_eq!(the_box(&host), "Write a draft.", "back, and not twice");
    assert_eq!(host.shell().start_problem, Some(StartProblem::Busy));
    assert!(!host.shell().starting());
    assert!(host.shell().task.open().is_empty());
    // Pressing again with the same words goes through once the app allows it.
    app.borrow_mut().new_task_answer = None;
    host.shell_mut().request_start();
    host.pump();
    assert_eq!(app.borrow().new_tasks.len(), 2);
    assert_eq!(host.shell().start_problem, None);
    assert_eq!(the_box(&host), "");
}

#[test]
fn a_start_the_serve_fails_later_gives_back_the_words_with_what_was_typed_since() {
    let (mut host, app) = slow();
    type_words(&mut host, "Sort them.");
    host.shell_mut().request_start();
    host.pump();
    assert!(host.shell().starting());
    // The owner types more while the serve works; then it fails.
    type_words(&mut host, "Also rename.");
    {
        let mut a = app.borrow_mut();
        a.new_task_answer = Some(StartProblem::ServeFailed);
        a.changed = true;
    }
    host.pump();
    assert_eq!(the_box(&host), "Sort them.\nAlso rename.");
    assert_eq!(host.shell().start_problem, Some(StartProblem::ServeFailed));
    assert!(!host.shell().starting());
    host.pump();
    host.pump();
    assert_eq!(
        the_box(&host),
        "Sort them.\nAlso rename.",
        "given back once"
    );
    assert!(sent(&app).is_empty());
}

#[test]
fn a_refused_first_message_stays_in_the_new_tasks_box_and_is_not_sent_twice() {
    let (mut host, app) = slow();
    type_words(&mut host, "Do it.");
    host.shell_mut().request_start();
    host.pump();
    app.borrow_mut().task_refuse = Some(tole_desktop::backend::TaskRefused::Unavailable);
    app.borrow_mut().finish_new_task(Some(idle()));
    host.pump();
    host.pump();
    assert_eq!(host.shell().task.composer_text("s1"), Some("Do it."));
    assert!(host.shell().task.refused("s1"), "the task page says so");
    assert!(!host.shell().task.first_pending("s1"));
    let before = sent(&app).len();
    // A later view does not send it again by itself.
    app.borrow_mut().changed = true;
    host.pump();
    host.pump();
    assert_eq!(sent(&app).len(), before);
    assert_eq!(host.shell().task.composer_text("s1"), Some("Do it."));
}

#[test]
fn with_three_tasks_open_the_start_is_refused_and_the_words_stay_in_the_box() {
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
    assert_eq!(the_box(&host), "One more thing.");
    assert_eq!(
        host.shell().start_problem,
        Some(StartProblem::TooMany { max: 3 })
    );
    assert_eq!(host.shell().task.open().len(), 3);
    assert!(!host.shell().starting());
    // Closing a tab makes room: the same words start a task.
    {
        let mut a = app.borrow_mut();
        a.tasks.remove(0);
        a.new_task_answer = None;
        a.changed = true;
    }
    host.pump();
    host.shell_mut().request_start();
    host.pump();
    app.borrow_mut().finish_new_task(Some(idle()));
    host.pump();
    assert_eq!(
        sent(&app),
        [(
            "s1".to_owned(),
            TaskCall::Send("One more thing.".to_owned())
        )]
    );
}

#[test]
fn with_no_app_the_words_come_back_and_nothing_is_asked() {
    let (mut host, app) = slow();
    assert!(host.quit_app().is_some());
    type_words(&mut host, "Anyone there?");
    host.shell_mut().request_start();
    host.pump();
    host.pump();
    assert_eq!(the_box(&host), "Anyone there?");
    assert_eq!(host.shell().start_problem, Some(StartProblem::NotReady));
    assert!(!host.shell().starting());
    assert!(app.borrow().new_tasks.is_empty());
}

#[test]
fn an_app_that_ends_while_a_start_is_out_gives_the_words_back() {
    let (mut host, _app) = slow();
    type_words(&mut host, "Half done.");
    host.shell_mut().request_start();
    host.pump();
    assert!(host.shell().starting());
    host.quit_app();
    host.pump();
    assert_eq!(the_box(&host), "Half done.");
    assert_eq!(host.shell().start_problem, Some(StartProblem::NotReady));
}

#[test]
fn a_start_is_refused_by_the_model_while_not_connected() {
    let (mut host, app, _) = common::host();
    host.pump();
    assert!(
        !host.shell().state.home().can_start,
        "the serve is starting"
    );
    type_words(&mut host, "Too early.");
    host.shell_mut().request_start();
    host.pump();
    assert!(app.borrow().new_tasks.is_empty());
    assert_eq!(the_box(&host), "Too early.", "nothing was taken");
}

/// A frame of the window on `host`, as the event loop draws it.
fn window(host: LiveHost) -> Runtime<LiveHost> {
    let mut rt = Runtime::new(host, view, (1200.0, 780.0), Env::new(true, 1.0));
    frames(&mut rt);
    rt
}

fn frames(rt: &mut Runtime<LiveHost>) {
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
}

/// The keys of every element drawn now.
fn drawn_keys(rt: &Runtime<LiveHost>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.key).collect()
}

#[test]
fn hostile_words_are_sent_as_written_once_and_are_in_no_element_key() {
    let hostile = "\u{202e}evil\0\u{1b}[31m `$(rm -rf /)` \u{200b}<b>x</b>";
    let (mut host, app) = slow();
    type_words(&mut host, hostile);
    host.shell_mut().request_start();
    host.pump();
    let mut rt = window(host);
    let mut seen = drawn_keys(&rt);
    app.borrow_mut().finish_new_task(Some(idle()));
    rt.update_if(|host, tx| run::poll(host, 0.0, tx));
    frames(&mut rt);
    seen.extend(drawn_keys(&rt));
    assert_eq!(
        sent(&app),
        [("s1".to_owned(), TaskCall::Send(hostile.to_owned()))],
        "the owner's own words are theirs, sent as written, once"
    );
    // The window drew the home page while the task was made and the task page
    // after: no element is keyed by the words, or by anything hidden.
    assert!(seen.len() > 10, "something was drawn: {seen:?}");
    for key in &seen {
        assert!(!key.chars().any(is_hidden_char), "{key:?}");
        for part in ["evil", "rm -rf", "<b>", "$("] {
            assert!(!key.contains(part), "{key:?}");
        }
    }
}

#[test]
fn a_hostile_folder_name_is_cleaned_and_the_path_is_what_the_start_asks_for() {
    let (mut host, app) = slow();
    host.shell_mut().state.apply(Action::AddFolder {
        name: "in\u{202e}voices\u{1b}[31m\nX".into(),
        path: "/w/in voices\nX".into(),
    });
    let added = host.shell().state.folders.last().unwrap().clone();
    assert!(!added.name.chars().any(is_hidden_char), "{:?}", added.name);
    assert!(!added.name.contains('\n'));
    host.shell_mut()
        .dispatch(Action::SelectFolder(Some(added.id)));
    type_words(&mut host, "Go.");
    host.shell_mut().request_start();
    host.pump();
    assert_eq!(app.borrow().new_tasks, [Some("/w/in voices\nX".to_owned())]);
}

#[test]
fn a_new_id_outside_the_serves_form_ends_the_start_and_gives_the_words_back() {
    let (mut host, app) = slow();
    {
        let mut a = app.borrow_mut();
        a.new_ids = vec!["../etc".into()];
        a.new_task_slow = false;
    }
    type_words(&mut host, "Keep me.");
    host.shell_mut().request_start();
    host.pump();
    host.pump();
    assert_eq!(the_box(&host), "Keep me.");
    assert_eq!(host.shell().start_problem, Some(StartProblem::Other));
    assert!(!host.shell().starting());
    // The app has no problem of its own to report here: a later change must
    // not read that as "none" and take the problem of this press away.
    app.borrow_mut().changed = true;
    host.pump();
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::Other));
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
