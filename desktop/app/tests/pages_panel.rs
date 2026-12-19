//! The task page's side panel and the rail's gauge, through the real hook and
//! the real pump against the double: what the driver's feed becomes on the
//! page, the tab the serve has nothing for, the gauge that follows the task
//! shown, and text from outside.

mod common;

use common::{paged, task_view};
use tole_desktop::driver::task::{LinkState as DriverLink, TaskView as DriverView};
use tole_desktop_model::task::{
    PanelBody, PanelChange, PanelFeed, PanelHistoryEntry, PanelTab, PanelUsage, Partial, Phase,
    MAX_CHANGE_ROWS, MAX_HISTORY_ROWS,
};
use tole_desktop_model::{is_hidden_char, Section};
use tole_rune_app::pages::task_view::model_view;
use tole_rune_ui::Host;

fn view(feed: PanelFeed) -> DriverView {
    let mut v = task_view(Phase::Idle, Some("Tidy"), DriverLink::Live);
    v.panel = feed;
    v
}

fn feed() -> PanelFeed {
    PanelFeed {
        history: vec![
            PanelHistoryEntry {
                seq: 0,
                text: "sort the invoices".into(),
            },
            PanelHistoryEntry {
                seq: 4,
                text: "and the scans".into(),
            },
        ],
        changes: vec![PanelChange {
            path: "invoices/01.pdf".into(),
            action: "edited".into(),
        }],
        complete: true,
        ..PanelFeed::default()
    }
}

fn usage(permille: u16) -> PanelUsage {
    PanelUsage {
        prompt_tokens: Some(100),
        completion_tokens: Some(20),
        context_permille: Some(permille),
        cost_micros: None,
    }
}

fn open(app: &common::Handle, tasks: Vec<(&str, Option<DriverView>)>) {
    let mut a = app.borrow_mut();
    a.tasks = tasks.into_iter().map(|(id, v)| (id.into(), v)).collect();
    a.changed = true;
}

#[test]
fn the_feed_becomes_the_pages_tabs_and_the_files_are_the_ones_the_history_names() {
    let (mut host, app, _) = paged();
    open(&app, vec![("s1", Some(view(feed())))]);
    host.pump();
    let panel = &host.shell().task.pane("s1").expect("a pane").panel;
    assert_eq!(panel.history().len(), 2);
    assert_eq!(panel.history()[1].text, "and the scans");
    assert_eq!(panel.changes().len(), 1);
    assert_eq!(panel.body(PanelTab::History, false), PanelBody::Rows);
    assert_eq!(panel.body(PanelTab::Changes, false), PanelBody::Rows);
    // The serve has no files route: the tab lists what the history says was
    // edited, and says that is what it lists, never a folder.
    assert_eq!(panel.body(PanelTab::Files, false), PanelBody::Rows);
    assert!(panel.files_derived());
    assert_eq!(panel.files()[0].path, "invoices/01.pdf");
    assert_eq!(panel.files()[0].action.as_deref(), Some("edited"));
    assert_eq!(
        panel.body(PanelTab::Usage, false),
        PanelBody::NotRead,
        "no usage was read: not read, never zeros"
    );
    assert_eq!(panel.usage(), None);
}

#[test]
fn a_task_still_being_read_says_partial_and_a_change_of_feed_keeps_the_owners_tab() {
    let (mut host, app, _) = paged();
    let mut reading = feed();
    reading.complete = false;
    open(&app, vec![("s1", Some(view(reading)))]);
    host.pump();
    let panel = &host.shell().task.pane("s1").expect("a pane").panel;
    assert_eq!(panel.partial(PanelTab::History), Some(Partial::Reading));
    host.shell_mut()
        .task
        .select_panel_tab("s1", PanelTab::History);
    open(&app, vec![("s1", Some(view(feed())))]);
    host.pump();
    let panel = &host.shell().task.pane("s1").unwrap().panel;
    assert_eq!(panel.selected(), PanelTab::History, "the owner's choice");
    assert_eq!(panel.partial(PanelTab::History), None, "read in full now");
}

#[test]
fn the_gauge_is_the_usage_of_the_task_shown_and_unknown_otherwise() {
    let (mut host, app, _) = paged();
    host.pump();
    assert!(host.shell().usage.is_none(), "nothing shown, nothing known");

    let mut with = feed();
    with.usage = Some(usage(480));
    open(
        &app,
        vec![("s1", Some(view(with))), ("s2", Some(view(feed())))],
    );
    host.pump();
    assert_eq!(host.shell().task.shown(), Some("s2"));
    assert!(
        host.shell().usage.is_none(),
        "the task shown has none: never the number of another task"
    );

    host.shell_mut().task.show("s1");
    host.pump();
    let gauge = host.shell().usage.expect("the shown task's usage");
    assert_eq!(gauge.context_text().as_deref(), Some("Context 48%"));

    host.shell_mut()
        .dispatch(tole_desktop_model::Action::SelectSection(
            Section::Approvals,
        ));
    host.pump();
    assert!(host.shell().usage.is_none(), "a section is no task");

    // A new reading of the same task moves the gauge on the next pump.
    host.shell_mut().task.show("s1");
    let mut again = feed();
    again.usage = Some(usage(900));
    open(&app, vec![("s1", Some(view(again)))]);
    host.pump();
    assert_eq!(
        host.shell().usage.and_then(|u| u.context_permille),
        Some(900)
    );
}

#[test]
fn a_task_that_vanished_or_has_no_view_has_no_gauge() {
    let (mut host, app, _) = paged();
    let mut with = feed();
    with.usage = Some(usage(300));
    open(&app, vec![("s1", Some(view(with)))]);
    host.pump();
    assert!(host.shell().usage.is_some());
    open(&app, vec![]);
    host.pump();
    assert!(host.shell().usage.is_none());
    open(&app, vec![("s9", None)]);
    host.pump();
    assert!(host.shell().usage.is_none(), "connecting: nothing known");
}

#[test]
fn text_from_outside_is_cleaned_cut_and_bounded_when_the_page_takes_it() {
    let (mut host, app, _) = paged();
    let evil = "a\u{202e}b\u{200b}c\nd\u{1b}[31me\u{2800}f".repeat(40);
    let mut hostile = PanelFeed {
        history: (0..(MAX_HISTORY_ROWS as u64 * 3))
            .map(|seq| PanelHistoryEntry {
                seq,
                text: evil.clone(),
            })
            .collect(),
        changes: (0..MAX_CHANGE_ROWS * 3)
            .map(|_| PanelChange {
                path: evil.clone(),
                action: evil.clone(),
            })
            .collect(),
        complete: true,
        ..PanelFeed::default()
    };
    hostile.usage = Some(usage(u16::MAX));
    open(&app, vec![("s1", Some(view(hostile)))]);
    host.pump();
    let panel = &host.shell().task.pane("s1").unwrap().panel;
    assert_eq!(panel.history().len(), MAX_HISTORY_ROWS, "memory is capped");
    assert_eq!(panel.changes().len(), MAX_CHANGE_ROWS);
    assert!(matches!(
        panel.partial(PanelTab::History),
        Some(Partial::Cut(_))
    ));
    let texts = panel
        .history()
        .iter()
        .map(|h| h.text.as_str())
        .chain(panel.changes().iter().flat_map(|c| [&*c.path, &*c.action]));
    for text in texts {
        assert!(!text.chars().any(is_hidden_char), "{text:?}");
        assert!(text.chars().count() <= 160, "cut: {}", text.chars().count());
    }
}

#[test]
fn the_models_view_carries_the_panel_feed_and_nothing_else_changes_it() {
    let mut driver = view(feed());
    driver.panel.usage = Some(usage(10));
    let model = model_view(&driver);
    assert_eq!(model.panel, driver.panel);
}

#[test]
fn a_pump_with_no_change_builds_no_task_view() {
    let (mut host, app, _) = paged();
    let mut with = feed();
    with.usage = Some(usage(300));
    open(&app, vec![("s1", Some(view(with)))]);
    host.pump();
    assert!(host.shell().usage.is_some());
    let before = app.borrow().task_view_reads;
    assert!(before > 0, "the change was read");
    for _ in 0..5 {
        host.pump();
    }
    assert_eq!(
        app.borrow().task_view_reads,
        before,
        "the gauge reads the page's view, not the app's"
    );
    assert!(host.shell().usage.is_some(), "and still draws it");
}
