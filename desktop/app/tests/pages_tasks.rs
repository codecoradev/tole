//! The task page connected to the app, through the real hook and the real pump
//! against a double: the open tasks and their views in, the page's calls and
//! closed tabs out, the refusals, the driver's view as the model's, hostile
//! text, and one whole round.

mod common;

use common::{paged, task_view};
use tole_desktop::backend::TaskRefused;
use tole_desktop::driver::task::{LinkState as DriverLink, TaskView as DriverView};
use tole_desktop::ui::TaskCall;
use tole_desktop_model::task::{LinkState, Phase, SendMode};
use tole_desktop_model::{is_hidden_char, Section};
use tole_rune_app::pages::task_view::model_view;
use tole_rune_ui::Host;

fn idle(title: Option<&str>) -> DriverView {
    task_view(Phase::Idle, title, DriverLink::Live)
}

#[test]
fn the_open_tasks_and_their_views_are_read_on_a_change_and_the_newest_takes_the_area() {
    let (mut host, app, _) = paged();
    host.pump();
    assert!(host.shell().task.open().is_empty());
    {
        let mut a = app.borrow_mut();
        a.tasks = vec![
            ("s1".into(), Some(idle(Some("Sort invoices")))),
            ("s2".into(), None),
        ];
        a.changed = true;
    }
    host.pump();
    let page = &host.shell().task;
    let open: Vec<_> = page.open().iter().map(|t| t.id.as_str()).collect();
    assert_eq!(open, ["s1", "s2"]);
    assert_eq!(page.tab_title(0).as_deref(), Some("Sort invoices"));
    assert_eq!(page.view("s1").expect("a view").link, LinkState::Live);
    assert_eq!(
        page.view("s2").expect("a pane").link,
        LinkState::Connecting,
        "a task with no driver yet is connecting, nothing is made up of it"
    );
    assert_eq!(
        page.shown(),
        Some("s2"),
        "the task opened last takes the area"
    );
}

#[test]
fn nothing_is_read_without_a_change_and_a_new_view_replaces_the_old() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.tasks = vec![("s1".into(), Some(idle(None)))];
        a.changed = true;
    }
    host.pump();
    // The app's list changes but says nothing: the page does not look.
    {
        let mut a = app.borrow_mut();
        a.tasks[0].1 = Some(task_view(Phase::Working, Some("x"), DriverLink::Live));
    }
    host.pump();
    assert_eq!(
        host.shell().task.view("s1").unwrap().status.phase,
        Phase::Idle
    );
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(
        host.shell().task.view("s1").unwrap().status.phase,
        Phase::Working
    );
}

#[test]
fn a_task_with_no_view_after_it_had_one_keeps_the_last_it_had() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.tasks = vec![("s1".into(), Some(idle(Some("Keep me"))))];
        a.changed = true;
    }
    host.pump();
    {
        let mut a = app.borrow_mut();
        a.tasks[0].1 = None;
        a.changed = true;
    }
    host.pump();
    assert_eq!(
        host.shell().task.view("s1").unwrap().title.as_deref(),
        Some("Keep me")
    );
}

#[test]
fn the_drivers_view_is_the_models_field_for_field_without_the_three_driver_only_ones() {
    let mut driver = task_view(Phase::WaitingApproval, Some("Tidy"), DriverLink::Lost);
    driver.parked = true;
    driver.loading = true;
    driver.history_complete = false;
    driver.total_rows = 41;
    driver.last_send_uncertain = true;
    driver.ignored = 3;
    driver.draft = "words back".into();
    driver.owner_rows = 2;
    driver.driver = 9;
    driver.deciding = vec!["apr-1".into()];
    driver.undecidable = vec!["apr-2".into()];
    driver.approvals_stale = true;
    let model = model_view(&driver);
    assert_eq!(model.status, driver.status);
    assert_eq!(model.link, LinkState::Lost);
    assert_eq!(
        (model.parked, model.loading, model.history_complete),
        (true, true, false)
    );
    assert_eq!(model.rows, driver.rows);
    assert_eq!(model.active, driver.active);
    assert_eq!(model.title.as_deref(), Some("Tidy"));
    assert_eq!(model.window, driver.window);
    assert_eq!(model.total_rows, 41);
    assert_eq!(model.approvals, driver.approvals);
    assert!(model.last_send_uncertain);
    assert_eq!((model.ignored, model.owner_rows, model.driver), (3, 2, 9));
    assert_eq!(model.draft, "words back");
    for (link, want) in [
        (DriverLink::Connecting, LinkState::Connecting),
        (DriverLink::Live, LinkState::Live),
        (DriverLink::Lost, LinkState::Lost),
        (DriverLink::Stopped, LinkState::Stopped),
    ] {
        driver.link = link;
        assert_eq!(model_view(&driver).link, want);
    }
}

/// A window with `s1` open and a view that takes a prompt.
fn with_task() -> (tole_rune_app::host::LiveHost, common::Handle) {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.tasks = vec![("s1".into(), Some(idle(None)))];
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().task.shown(), Some("s1"));
    assert_eq!(
        host.shell().task.view("s1").unwrap().status.send,
        SendMode::Send
    );
    (host, app)
}

#[test]
fn a_prompt_goes_to_the_app_once_with_the_owners_words() {
    let (mut host, app) = with_task();
    host.shell_mut()
        .task
        .composer_mut("s1")
        .replace_text("Sort my invoices");
    assert!(host.shell_mut().task.enter("s1", false));
    host.pump();
    host.pump();
    host.pump();
    assert_eq!(
        app.borrow().task_log,
        [("s1".to_owned(), TaskCall::Send("Sort my invoices".into()))]
    );
    assert_eq!(host.shell().task.composer_text("s1"), Some(""));
}

#[test]
fn a_prompt_the_app_refuses_gives_its_words_back_and_says_so() {
    for refusal in [
        TaskRefused::NotOpen,
        TaskRefused::Unavailable,
        TaskRefused::Busy,
    ] {
        let (mut host, app) = with_task();
        app.borrow_mut().task_refuse = Some(refusal);
        host.shell_mut()
            .task
            .composer_mut("s1")
            .replace_text("Sort my invoices");
        host.shell_mut().task.enter("s1", false);
        let pump = host.pump();
        assert!(pump.dirty, "{refusal:?}: the words and the note are drawn");
        let page = &host.shell().task;
        assert_eq!(
            page.composer_text("s1"),
            Some("Sort my invoices"),
            "{refusal:?}"
        );
        assert!(page.refused("s1"), "{refusal:?}");
        assert_eq!(app.borrow().task_log.len(), 1, "{refusal:?}: tried once");
    }
}

#[test]
fn a_refused_stop_leaves_the_box_alone_and_a_stop_is_sent_once() {
    let (mut host, app) = with_task();
    let mut working = task_view(Phase::Working, None, DriverLink::Live);
    working.status.can_stop = true;
    {
        let mut a = app.borrow_mut();
        a.tasks[0].1 = Some(working);
        a.changed = true;
    }
    host.pump();
    host.shell_mut()
        .task
        .composer_mut("s1")
        .replace_text("half a thought");
    app.borrow_mut().task_refuse = Some(TaskRefused::Unavailable);
    host.shell_mut().task.stop("s1");
    host.pump();
    assert_eq!(app.borrow().task_log, [("s1".to_owned(), TaskCall::Stop)]);
    let page = &host.shell().task;
    assert_eq!(page.composer_text("s1"), Some("half a thought"));
    assert!(!page.refused("s1"), "a Stop is not the message's note");
}

#[test]
fn the_lists_own_calls_reach_the_driver_in_order() {
    let (mut host, app) = with_task();
    host.shell_mut().task.toggle_group("s1", 4);
    host.shell_mut().task.toggle_group("s1", 7);
    host.pump();
    assert_eq!(
        app.borrow().task_log,
        [
            ("s1".to_owned(), TaskCall::Toggle(4)),
            ("s1".to_owned(), TaskCall::Toggle(7)),
        ]
    );
}

#[test]
fn a_closed_tab_lets_go_of_the_task_once_and_it_does_not_come_back() {
    let (mut host, app) = with_task();
    app.borrow_mut().close_removes = true;
    host.shell_mut().task.close("s1");
    host.pump();
    host.pump();
    assert_eq!(app.borrow().closed, ["s1"], "once");
    assert!(host.shell().task.open().is_empty());
    assert_eq!(host.shell().task.shown(), None);

    // Later changes of the app (here a task of its own, then the same list
    // again) neither bring the tab back nor let go of the task a second time.
    {
        let mut a = app.borrow_mut();
        a.tasks.push(("s9".into(), Some(idle(Some("Other")))));
        a.changed = true;
    }
    host.pump();
    app.borrow_mut().changed = true;
    host.pump();
    host.pump();
    let open: Vec<_> = host
        .shell()
        .task
        .open()
        .iter()
        .map(|t| t.id.clone())
        .collect();
    assert_eq!(open, ["s9"], "only what the app lists");
    assert_eq!(app.borrow().closed, ["s1"], "still once");
}

#[test]
fn a_task_the_app_still_lists_after_the_close_is_the_apps_word_not_a_second_close() {
    // The real app drops the task in `close_task`; this double does not, to
    // show who decides: the app's list, and the tab follows it once.
    let (mut host, app) = with_task();
    app.borrow_mut().close_removes = false;
    host.shell_mut().task.close("s1");
    host.pump();
    assert_eq!(app.borrow().closed, ["s1"]);
    app.borrow_mut().changed = true;
    host.pump();
    host.pump();
    let open: Vec<_> = host
        .shell()
        .task
        .open()
        .iter()
        .map(|t| t.id.clone())
        .collect();
    assert_eq!(open, ["s1"], "the app lists it, so the page does");
    assert_eq!(app.borrow().closed, ["s1"], "and nothing is closed again");
}

#[test]
fn an_id_outside_the_serves_form_never_becomes_a_tab_and_a_title_is_cleaned() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.tasks = vec![
            ("../x\n<b>".into(), Some(idle(Some("evil")))),
            (
                "s1".into(),
                Some(idle(Some("\u{202e}Sort\u{0}\ninvoices\u{7}"))),
            ),
        ];
        a.changed = true;
    }
    host.pump();
    let page = &host.shell().task;
    let open: Vec<_> = page.open().iter().map(|t| t.id.as_str()).collect();
    assert_eq!(open, ["s1"]);
    let title = page.tab_title(0).expect("a title");
    assert!(
        !title.chars().any(is_hidden_char) && !title.contains('\n'),
        "{title:?}"
    );
    // The sidebar rows are built from the same list: the id is no row there
    // either (it would be an element key and the id of a press).
    let groups = host.shell().groups.clone().expect("a known list");
    let rows: Vec<_> = groups.iter().flat_map(|g| g.rows.iter()).collect();
    let row_ids: Vec<_> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(row_ids, ["s1"]);
    for text in rows.iter().flat_map(|r| r.title.iter().chain([&r.id])) {
        assert!(
            !text.chars().any(is_hidden_char) && !text.contains('\n'),
            "{text:?}"
        );
    }
}

#[test]
fn a_row_pressed_on_the_sidebar_opens_the_task_and_it_shows_once_the_app_lists_it() {
    let (mut host, app, _) = paged();
    host.pump();
    host.shell_mut().request_open("s2");
    host.pump();
    assert_eq!(app.borrow().opens, ["s2"], "opened once by the host");
    assert_eq!(host.shell().task.shown(), None, "not listed yet");
    {
        let mut a = app.borrow_mut();
        a.tasks = vec![("s2".into(), Some(idle(Some("Old task"))))];
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().task.shown(), Some("s2"));
    assert_eq!(app.borrow().opens.len(), 1);
}

#[test]
fn a_whole_round_open_write_run_stop_and_close() {
    let (mut host, app, _) = paged();
    host.pump();
    // The app opens a task; the page shows it, empty and ready for a prompt.
    {
        let mut a = app.borrow_mut();
        a.close_removes = true;
        a.tasks = vec![("s1".into(), Some(idle(None)))];
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().task.shown(), Some("s1"));
    host.shell_mut()
        .dispatch(tole_desktop_model::Action::SelectSection(
            Section::Approvals,
        ));
    assert_eq!(host.shell().task.shown(), None, "a section takes the area");

    // The owner comes back to the tab and writes.
    host.shell_mut().task.show("s1");
    host.shell_mut()
        .task
        .composer_mut("s1")
        .replace_text("Sort my invoices");
    assert!(host.shell_mut().task.enter("s1", false));
    host.pump();
    assert_eq!(
        app.borrow().task_log,
        [("s1".to_owned(), TaskCall::Send("Sort my invoices".into()))]
    );

    // The driver took it: the task runs, with a name for its tab, and can stop.
    let mut running = task_view(Phase::Working, Some("Sort my invoices"), DriverLink::Live);
    running.status.can_stop = true;
    running.owner_rows = 1;
    {
        let mut a = app.borrow_mut();
        a.tasks[0].1 = Some(running);
        a.changed = true;
    }
    host.pump();
    let page = &host.shell().task;
    assert_eq!(page.tab_title(0).as_deref(), Some("Sort my invoices"));
    assert!(page.view("s1").unwrap().status.can_stop);
    assert_eq!(
        page.composer_text("s1"),
        Some(""),
        "taken: the words stay gone"
    );
    host.shell_mut().task.stop("s1");
    host.pump();
    assert_eq!(app.borrow().task_log.len(), 2);
    assert_eq!(app.borrow().task_log[1].1, TaskCall::Stop);

    // The owner closes the tab: the app lets go of it once.
    host.shell_mut().task.close("s1");
    host.pump();
    host.pump();
    assert_eq!(app.borrow().closed, ["s1"]);
    assert!(host.shell().task.open().is_empty());
}
