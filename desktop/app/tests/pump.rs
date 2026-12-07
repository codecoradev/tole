//! The pump between the shell model and the app, against a double: the serve
//! starting, ready with its counts, a failure, a press forwarded once, the clock,
//! and the app ended in order.

mod common;

use common::{boot_shell, host, installed, running, task_view};
use tole_desktop::driver::task::LinkState;
use tole_desktop_model::strings::{serve_state_label, StartProblem};
use tole_desktop_model::task::Phase;
use tole_desktop_model::{
    Badge, ConnectionStatus, ListNote, OwnerAction, ServeFailure, ServeState, TaskGroupKey,
};
use tole_rune_app::host::LiveHost;
use tole_rune_ui::moment::press_of;
use tole_rune_ui::Host;

#[test]
fn a_serve_that_is_starting_reads_as_connecting_with_nothing_known() {
    let (mut host, app, _) = host();
    let pump = host.pump();
    assert!(pump.dirty, "the first look always draws");
    let m = host.shell();
    assert_eq!(m.serve, Some(ServeState::Starting));
    assert_eq!(m.state.connection.status, ConnectionStatus::Connecting);
    assert_eq!(
        m.state.approvals_pending,
        Badge::Unknown,
        "unknown, never zero"
    );
    assert_eq!(m.state.skills_new, Badge::Unknown);
    assert_eq!(m.state.automations_on, Badge::Unknown);
    assert!(m.actionable);
    assert!(m.groups.is_none(), "no list is not an empty list");
    assert!(m.usage.is_none());
    // The starting moment says it in the serve's words, as its first line, so
    // the notice stands down: one sentence, one announcement.
    let moment = m.moment_view().expect("a starting moment");
    assert_eq!(moment.lines[0], serve_state_label(&ServeState::Starting));
    assert_eq!(m.notice(), None, "the moment says it is starting");
    assert_eq!(app.borrow().refreshes, 1);
    // The folder the app started in is the shell's first one.
    assert_eq!(m.state.folders[0].path, "/w/Invoices");
}

#[test]
fn a_ready_serve_connects_and_shows_its_counts_and_no_notice() {
    let (mut host, app, _) = host();
    host.pump();
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        a.approvals = Badge::Count(2);
        a.skills = Badge::Count(1);
        a.automations = Badge::Count(0);
        a.changed = true;
    }
    assert!(host.pump().dirty);
    let m = host.shell();
    assert_eq!(m.serve, Some(running()));
    assert_eq!(m.state.connection.status, ConnectionStatus::Connected);
    assert_eq!(m.state.approvals_pending, Badge::Count(2));
    assert_eq!(m.state.skills_new, Badge::Count(1));
    assert_eq!(m.state.automations_on, Badge::Count(0));
    assert!(m.notice().is_none(), "a ready serve has no notice");
    // Ready, and no index behind the window and no task open: still not a
    // known list (never "no tasks", and no folder header with no row).
    assert!(m.groups.is_none());
    assert_eq!(m.list_note, None);
}

#[test]
fn a_failure_offers_the_button_the_model_calls_for_and_a_press_goes_out_once() {
    for (failure, want) in [
        (
            ServeFailure::StartFailed {
                detail: "no port".into(),
            },
            OwnerAction::Retry,
        ),
        (ServeFailure::NotTole, OwnerAction::RestartServe),
    ] {
        let (mut host, app, _) = host();
        {
            let mut a = app.borrow_mut();
            a.serve = ServeState::Failed(failure);
            a.changed = true;
        }
        host.pump();
        // The moment draws the button and says the serve's words; the notice
        // offers no second button for the same action and does not say them
        // twice.
        let moment = host.shell().moment_view().expect("a failure has a moment");
        assert_eq!(
            moment.lines[0],
            serve_state_label(&host.shell().serve.clone().unwrap())
        );
        assert_eq!(host.shell().notice(), None, "one button, one sentence");
        assert_eq!(press_of(Some(&moment), true).expect("a button").0, want);
        assert_eq!(
            host.shell().state.connection.status,
            ConnectionStatus::Unreachable
        );

        host.shell_mut().press_owner_action(want);
        assert!(host.pump().dirty);
        assert_eq!(app.borrow().owner_actions, [want]);
        // Taken: later pumps do not press it again.
        host.pump();
        host.pump();
        assert_eq!(app.borrow().owner_actions, [want], "once");
    }
}

#[test]
fn a_notice_has_no_button_when_there_is_no_app_to_press_it_on() {
    let (mut host, app, _) = host();
    {
        let mut a = app.borrow_mut();
        a.serve = ServeState::Failed(ServeFailure::GaveUp {
            attempts: 3,
            detail: "stopped".into(),
        });
        a.actionable = false;
        a.changed = true;
    }
    host.pump();
    // No button anywhere; the moment says the serve's words, so no notice too.
    let moment = host.shell().moment_view().expect("a moment");
    assert_eq!(press_of(Some(&moment), false), None);
    assert_eq!(host.shell().notice(), None);
}

#[test]
fn new_task_goes_to_the_app_in_the_folder_it_was_pressed_in_and_only_once() {
    let (mut host, app, _) = host();
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        // The serve makes a task for each start, so the second press is allowed.
        a.new_ids = vec!["s1".into(), "s2".into()];
    }
    host.pump();
    let folder = host.shell().state.folders[0].id;
    host.shell_mut()
        .state
        .apply(tole_desktop_model::Action::SelectFolder(Some(folder)));
    host.shell_mut().request_start();
    host.pump();
    host.pump();
    assert_eq!(app.borrow().new_tasks, [Some("/w/Invoices".to_owned())]);

    // No folder selected: the serve's own workspace (`None`).
    host.shell_mut()
        .state
        .apply(tole_desktop_model::Action::SelectFolder(None));
    host.shell_mut().request_start();
    host.pump();
    assert_eq!(app.borrow().new_tasks.len(), 2);
    assert_eq!(app.borrow().new_tasks[1], None);
}

#[test]
fn what_the_app_refuses_is_told_in_the_models_words_until_the_next_press() {
    let (mut host, app, _) = host();
    app.borrow_mut().serve = running();
    host.pump();
    // "New task" refused: the app says why, asked after the call.
    app.borrow_mut().new_task_answer = Some(StartProblem::TooMany { max: 3 });
    host.shell_mut().request_start();
    host.pump();
    assert_eq!(
        host.shell().start_problem,
        Some(StartProblem::TooMany { max: 3 })
    );
    // The serve fails the task later: the next change tells it.
    app.borrow_mut().new_task_answer = Some(StartProblem::ServeFailed);
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::ServeFailed));
    // The next try that works clears it.
    app.borrow_mut().new_task_answer = None;
    host.shell_mut().request_start();
    host.pump();
    assert_eq!(host.shell().start_problem, None);

    // A task row pressed goes to the app once, with its id; a refusal is told.
    app.borrow_mut().open_answer = Some(StartProblem::TooMany { max: 3 });
    host.shell_mut().request_open("s7");
    host.pump();
    host.pump();
    assert_eq!(app.borrow().opens, ["s7"]);
    assert_eq!(
        host.shell().start_problem,
        Some(StartProblem::TooMany { max: 3 })
    );
    // It stays through the app's changes while its cause holds (three tasks
    // are open), until a press that works.
    app.borrow_mut().tasks = (1..=3).map(|n| (format!("t{n}"), None)).collect();
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(
        host.shell().start_problem,
        Some(StartProblem::TooMany { max: 3 })
    );
    app.borrow_mut().open_answer = None;
    host.shell_mut().request_open("s7");
    host.pump();
    assert_eq!(host.shell().start_problem, None);
}

#[test]
fn a_refused_open_for_too_many_tasks_goes_when_a_tab_is_closed() {
    let (mut host, app, _) = host();
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        a.tasks = (1..=3).map(|n| (format!("t{n}"), None)).collect();
        a.open_answer = Some(StartProblem::TooMany { max: 3 });
        a.changed = true;
    }
    host.shell_mut().request_open("s7");
    host.pump();
    let too_many = Some(StartProblem::TooMany { max: 3 });
    assert_eq!(host.shell().start_problem, too_many);
    // Another change with all three still open: the words are still true.
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(host.shell().start_problem, too_many);
    // The owner closes a tab: the cause is gone, and so is the notice.
    {
        let mut a = app.borrow_mut();
        a.tasks.pop();
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().start_problem, None);
}

#[test]
fn a_refused_open_for_a_serve_that_is_not_ready_goes_when_it_is() {
    let (mut host, app, _) = host();
    {
        let mut a = app.borrow_mut();
        a.open_answer = Some(StartProblem::NotReady);
        a.changed = true;
    }
    host.shell_mut().request_open("s7");
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::NotReady));
    // Still starting: still true.
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::NotReady));
    // Connected: the notice goes, and the app's own problem (none) shows.
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().start_problem, None);
}

#[test]
fn a_refused_open_that_is_about_the_press_stays_until_the_next_press() {
    let (mut host, app, _) = host();
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        a.open_answer = Some(StartProblem::Other);
        a.changed = true;
    }
    host.shell_mut().request_open("s7");
    host.pump();
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(host.shell().start_problem, Some(StartProblem::Other));
}

#[test]
fn the_open_tasks_are_the_sidebar_rows_with_what_their_views_say() {
    let (mut host, app, _) = host();
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        a.tasks = vec![
            (
                "s1".into(),
                Some(task_view(
                    Phase::Working,
                    Some("Fix invoices"),
                    LinkState::Live,
                )),
            ),
            (
                "s2".into(),
                Some(task_view(Phase::WaitingApproval, None, LinkState::Live)),
            ),
            ("s3".into(), None), // its driver is not up yet
        ];
        a.changed = true;
    }
    host.pump();
    let groups = host.shell().groups.clone().expect("a known list");
    let rows: Vec<_> = groups.iter().flat_map(|g| g.rows.iter()).collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        host.shell().list_note,
        Some(ListNote::OnlyOpen),
        "no index: the open tasks alone, and it says so"
    );
    assert_eq!(groups.len(), 1, "no header for a folder with no task");
    let folder = match groups[0].key {
        TaskGroupKey::Folder(id) => id,
        TaskGroupKey::QuickChats => panic!("the workspace's group comes first"),
    };
    assert!(rows.iter().all(|r| r.folder == Some(folder)));
    let by = |id: &str| rows.iter().find(|r| r.id == id).copied().unwrap();
    assert_eq!(by("s1").title.as_deref(), Some("Fix invoices"));
    assert_eq!(by("s1").phase(), Phase::Working);
    assert!(by("s2").needs_you(), "an approval waits on it");
    assert!(!by("s3").needs_you());
    // Nothing is made up: no time, no preview.
    assert!(rows
        .iter()
        .all(|r| r.last_activity_ms.is_none() && r.preview.is_none()));
}

#[test]
fn the_app_is_read_only_when_it_says_something_changed() {
    let (mut host, app, _) = host();
    host.pump();
    assert_eq!(app.borrow().refreshes, 1, "the first look reads it");
    host.pump();
    host.pump();
    assert_eq!(app.borrow().refreshes, 1, "no change, no read");
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(app.borrow().refreshes, 2);
}

#[test]
fn the_clock_moves_with_the_minute_and_the_pump_says_when_to_look_again() {
    let (mut host, _app, clock) = host();
    let start = 1_700_000_000_000_u64;
    clock.set(start);
    host.pump();
    assert_eq!(host.shell().now_ms, start);
    // Within the minute: nothing changes, nothing redraws.
    clock.set(start + 1_000);
    let again = host.pump();
    assert!(!again.dirty);
    assert_eq!(host.shell().now_ms, start);
    // The wake-up is for just past the next minute.
    let into_minute = start % 60_000;
    assert_eq!(
        again.look_in.as_millis() as u64,
        60_000 - (start + 1_000) % 60_000 + 50,
        "{into_minute}"
    );
    // A minute on: the model moves and redraws.
    clock.set(start + 61_000);
    let next = host.pump();
    assert!(next.dirty);
    assert_eq!(host.shell().now_ms, start + 61_000);
}

#[test]
fn the_apps_wake_up_is_the_loops_and_the_loop_wakes_once_at_the_start() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let (host, app, _) = host();
    let woken = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&woken);
    host.attach_waker(Arc::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    }));
    assert_eq!(
        woken.load(Ordering::SeqCst),
        1,
        "the first pump needs no change"
    );
    assert!(app.borrow().log.contains(&"set_wake".to_owned()));
    // The app's own wake-up reaches the loop's.
    let wake = app.borrow_mut().wake.take().expect("the app was given one");
    wake();
    assert_eq!(woken.load(Ordering::SeqCst), 2);
}

#[test]
fn the_app_ends_once_after_its_last_look_and_nothing_reaches_it_after() {
    let (mut host, app, _) = host();
    app.borrow_mut().serve = running();
    host.pump();
    host.shell_mut().request_start();
    host.pump();
    assert_eq!(app.borrow().log, ["refresh", "new_task"]);

    assert_eq!(host.quit_app().as_deref(), Some("fake report"));
    assert_eq!(
        app.borrow().log,
        ["refresh", "new_task", "quit"],
        "in order"
    );
    assert_eq!(host.quit_app(), None, "once, however many paths ask");
    assert!(!host.slot().is_live());

    // A press that comes late finds no app, is dropped, and is not kept.
    host.shell_mut().request_start();
    host.shell_mut().press_owner_action(OwnerAction::Retry);
    host.pump();
    host.pump();
    assert_eq!(app.borrow().log, ["refresh", "new_task", "quit"]);
    assert!(app.borrow().owner_actions.is_empty());
    assert_eq!(host.shell_mut().take_start(), None);
}

#[test]
fn an_app_that_could_not_start_is_a_failure_with_no_button_and_nothing_to_end() {
    use std::path::Path;
    use tole_desktop::app::Boot;

    // `/` cannot be a workspace: the app refuses, no serve is started.
    let boot = Boot::from_parts("/".into(), None, None, Path::new("/tmp"), 7);
    let slot = tole_rune_app::live::Slot::new();
    let mut host = tole_rune_app::run::start(&boot, &slot, Box::new(tole_rune_app::hooks::NoPages));
    assert!(!slot.is_live());
    host.pump();
    let m = host.shell();
    assert_eq!(m.state.connection.status, ConnectionStatus::Unreachable);
    assert!(!m.actionable);
    let moment = m.moment_view().expect("it says so");
    assert_eq!(press_of(Some(&moment), false), None, "no button");
    assert_eq!(
        m.notice(),
        None,
        "the moment says it, the notice is not repeated"
    );
    assert!(matches!(
        m.serve,
        Some(ServeState::Failed(ServeFailure::StartFailed { .. }))
    ));
    assert!(
        m.state.folders.is_empty(),
        "the refused folder is not shown as one"
    );
    assert_eq!(host.quit_app(), None);
}

#[test]
fn a_host_made_for_the_boot_shell_starts_from_it() {
    let (slot_handle, slot) = installed();
    let host = LiveHost::new(boot_shell(), slot);
    assert_eq!(host.shell().state.folders.len(), 1);
    assert!(host.shell().actionable, "there is an app");
    assert!(slot_handle.borrow().log.is_empty(), "nothing was asked yet");
}
