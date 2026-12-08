//! "Open the folder" through the real pump against the double: the press goes to
//! the opener once, with the folder the model chose and never a path from a
//! task; what the opener says reaches the page of the task; a press the model
//! has no folder for goes nowhere; and the serve is never asked.

mod common;

use common::{paged, task_view, Handle};
use tole_desktop::driver::task::LinkState as DriverLink;
use tole_desktop_model::strings::done::OPEN_NOT_FOUND;
use tole_desktop_model::task::Phase;
use tole_desktop_model::OpenOutcome;
use tole_rune_app::host::LiveHost;
use tole_rune_ui::Host;

/// A paged host with task `s1` open and read, in the folder the app places it
/// in (the first real folder of the shell, `/w/Invoices`).
fn with_task() -> (LiveHost, Handle) {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.tasks = vec![(
            "s1".into(),
            Some(task_view(Phase::Idle, Some("Tidy"), DriverLink::Live)),
        )];
        a.changed = true;
    }
    host.pump();
    (host, app)
}

#[test]
fn the_press_opens_the_tasks_folder_once_and_not_through_the_serve() {
    let (mut host, app) = with_task();
    let calls_before = app.borrow().log.len();
    assert!(
        host.shell().task_folder("s1").is_some(),
        "the button is drawn"
    );
    host.shell_mut().open_task_folder("s1");
    // The same press again before the host looked: one request, not two.
    host.shell_mut().open_task_folder("s1");
    let pump = host.pump();
    assert!(pump.dirty);
    assert_eq!(app.borrow().folders_opened, ["/w/Invoices"]);
    assert_eq!(
        app.borrow().log.len(),
        calls_before,
        "the app was not asked"
    );
    // Nothing is kept to send again.
    host.pump();
    assert_eq!(app.borrow().folders_opened.len(), 1);
    // An open that worked leaves the page with nothing to say.
    let pane = host.shell().task.pane("s1").expect("a pane");
    assert_eq!(pane.done.folder_note(), None);
}

#[test]
fn what_the_opener_says_of_a_failed_open_reaches_the_page_and_a_new_press_forgets_it() {
    let (mut host, app) = with_task();
    app.borrow_mut().open_folder_answer = OpenOutcome::NotFound;
    host.shell_mut().open_task_folder("s1");
    host.pump();
    let pane = host.shell().task.pane("s1").expect("a pane");
    assert_eq!(pane.done.folder_note(), Some(OPEN_NOT_FOUND));

    // The next press clears the old answer at once, before the host answers.
    app.borrow_mut().open_folder_answer = OpenOutcome::Opened;
    host.shell_mut().open_task_folder("s1");
    let pane = host.shell().task.pane("s1").expect("a pane");
    assert_eq!(pane.done.folder_note(), None);
    host.pump();
    assert_eq!(app.borrow().folders_opened.len(), 2);
    let pane = host.shell().task.pane("s1").expect("a pane");
    assert_eq!(pane.done.folder_note(), None);
}

#[test]
fn a_task_with_no_known_folder_has_no_button_and_a_stale_press_opens_nothing() {
    let (mut host, app) = with_task();
    // A task the list does not have: no folder, no request.
    assert!(host.shell().task_folder("s9").is_none());
    host.shell_mut().open_task_folder("s9");
    host.pump();
    assert!(app.borrow().folders_opened.is_empty());
}

#[test]
fn a_list_that_is_not_known_gives_no_folder() {
    // No serve is ready: the list is unknown and so is every task's folder.
    let (mut host, app, _) = paged();
    app.borrow_mut().tasks = vec![(
        "s1".into(),
        Some(task_view(Phase::Idle, None, DriverLink::Live)),
    )];
    app.borrow_mut().serve = tole_desktop_model::ServeState::Starting;
    app.borrow_mut().changed = true;
    host.pump();
    assert!(host.shell().task_folder("s1").is_none());
    host.shell_mut().open_task_folder("s1");
    host.pump();
    assert!(app.borrow().folders_opened.is_empty());
}
