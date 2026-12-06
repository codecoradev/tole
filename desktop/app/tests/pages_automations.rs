//! The Automations page connected to the app, through the real hook and the
//! real pump against a double: the driver's page in, each press out once and in
//! order, the refusals, "Open in Approvals", hostile text, and one whole round.

mod common;

use common::{assert_clean, known, paged, request};
use tole_desktop::driver::automations::{AutomationsView as DriverView, History};
use tole_desktop::ui::automations::{AutomationsCall, AutomationsRefused};
use tole_desktop_model::{
    Action, AutomationId, Badge, Load, NextRun, Notice, RawJob, Scheduler, Section, Switch,
};
use tole_rune_app::host::LiveHost;
use tole_rune_ui::Host;

fn job(id: &str, name: &str, state: &str) -> RawJob {
    RawJob {
        id: id.into(),
        name: name.into(),
        schedule: "0 2 * * *".into(),
        timezone: "UTC".into(),
        state: state.into(),
        next_run: (state == "active").then_some(1_000),
        next: "2026-11-22 02:00 UTC".into(),
        last: None,
        missed: 0,
        blocked: 0,
        created_by: "cli".into(),
        awaiting_review: false,
        folder: None,
    }
}

/// The driver's page: `on` is on, `off` is paused.
fn read(jobs: Vec<RawJob>) -> DriverView {
    let mut view = DriverView::not_loaded();
    view.page.loaded(jobs, Scheduler::new(true, Some("serve")));
    view
}

fn two_jobs() -> DriverView {
    read(vec![
        job("on", "Nightly", "active"),
        job("off", "Weekly", "paused"),
    ])
}

fn open_page(host: &mut LiveHost) {
    host.shell_mut()
        .dispatch(Action::SelectSection(Section::Automations));
}

/// A window on the Automations page with two jobs, read once.
fn on_page() -> (LiveHost, common::Handle) {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.auto = two_jobs();
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    (host, app)
}

#[test]
fn the_drivers_page_is_read_when_the_page_is_opened_and_not_while_another_is_shown() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.auto = two_jobs();
        a.auto.left_out = 3;
        a.auto.history = History {
            load: Load::Ready,
            more_at_least: 4,
            links_known: false,
            feed: Default::default(),
        };
        a.auto.toggling = Some(AutomationId::new("on"));
        a.changed = true;
    }
    host.pump();
    assert!(
        host.shell().automations.page.rows.is_empty(),
        "home is shown"
    );

    open_page(&mut host);
    let pump = host.pump();
    assert!(pump.dirty, "read before it is drawn, with no change");
    let page = &host.shell().automations;
    assert_eq!(page.page.rows.len(), 2);
    assert_eq!(page.page.rows[0].switch, Switch::On);
    assert_eq!(page.left_out, 3);
    assert_eq!(page.history.load, Load::Ready);
    assert_eq!(page.history.more_at_least, 4);
    assert!(!page.history.links_known);
    assert_eq!(page.toggling, Some(AutomationId::new("on")));
}

#[test]
fn the_rail_count_follows_the_page_and_an_unread_list_is_never_a_zero() {
    let (mut host, app, _) = paged();
    open_page(&mut host);
    host.pump();
    assert_eq!(host.shell().state.automations_on, Badge::Unknown);
    {
        let mut a = app.borrow_mut();
        a.auto = two_jobs();
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().state.automations_on, Badge::Count(1));
    // The driver cannot read the list again: the rows stay, the count does not.
    {
        let mut a = app.borrow_mut();
        a.auto.page.load_failed("down");
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().state.automations_on, Badge::Unknown);
}

#[test]
fn the_switch_the_pick_and_the_dismissal_go_out_once_each_and_oldest_first() {
    let (mut host, app) = on_page();
    let on = AutomationId::new("on");
    let off = AutomationId::new("off");
    host.shell_mut().automations_switch(&on);
    host.shell_mut().automations_select(&off);
    host.shell_mut().automations_dismiss();
    assert_eq!(host.shell().pending_automations_calls(), 3);
    host.pump();
    host.pump();
    assert_eq!(
        app.borrow().auto_calls,
        [
            AutomationsCall::SetEnabled {
                id: "on".into(),
                enabled: false
            },
            AutomationsCall::Select("off".into()),
            AutomationsCall::DismissNotice,
        ]
    );
    assert_eq!(host.shell().pending_automations_calls(), 0);
}

#[test]
fn a_switch_moves_only_when_the_driver_says_so() {
    let (mut host, app) = on_page();
    host.shell_mut()
        .automations_switch(&AutomationId::new("on"));
    host.pump();
    assert_eq!(
        host.shell().automations.page.rows[0].switch,
        Switch::On,
        "the press moved nothing"
    );
    {
        let mut a = app.borrow_mut();
        a.auto = read(vec![
            job("on", "Nightly", "paused"),
            job("off", "Weekly", "paused"),
        ]);
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().automations.page.rows[0].switch, Switch::Off);
}

#[test]
fn a_switch_the_app_cannot_take_says_so_and_the_notice_stays_until_it_is_dismissed() {
    for refusal in [AutomationsRefused::NoServe, AutomationsRefused::Busy] {
        let (mut host, app) = on_page();
        app.borrow_mut().auto_refuse = Some(refusal);
        host.shell_mut()
            .automations_switch(&AutomationId::new("on"));
        let pump = host.pump();
        assert!(pump.dirty, "{refusal:?}: the notice must be drawn");
        assert_eq!(
            host.shell().automations.page.notice,
            Some(Notice::NotReached),
            "{refusal:?}"
        );
        assert_eq!(
            host.shell().automations.page.rows[0].switch,
            Switch::On,
            "nothing was changed on the serve"
        );

        // The driver changes and its page has no such notice: the owner's
        // line stays.
        {
            let mut a = app.borrow_mut();
            a.auto_refuse = None;
            a.changed = true;
        }
        host.pump();
        assert_eq!(
            host.shell().automations.page.notice,
            Some(Notice::NotReached)
        );

        // Dismissed, it goes and does not come back.
        host.shell_mut().automations_dismiss();
        host.pump();
        app.borrow_mut().changed = true;
        host.pump();
        assert_eq!(host.shell().automations.page.notice, None);
    }
}

#[test]
fn a_switch_that_is_taken_clears_an_earlier_notice_of_a_refusal() {
    let (mut host, app) = on_page();
    app.borrow_mut().auto_refuse = Some(AutomationsRefused::Busy);
    host.shell_mut()
        .automations_switch(&AutomationId::new("on"));
    host.pump();
    assert!(host.shell().automations.page.notice.is_some());
    app.borrow_mut().auto_refuse = None;
    host.shell_mut().automations.page.dismiss_notice();
    host.shell_mut()
        .automations_switch(&AutomationId::new("off"));
    host.pump();
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(host.shell().automations.page.notice, None);
}

#[test]
fn picking_a_row_keeps_the_pick_until_the_driver_has_it_and_is_told_once() {
    let (mut host, app) = on_page();
    host.shell_mut()
        .automations_select(&AutomationId::new("off"));
    host.pump();
    assert_eq!(
        host.shell().automations.page.selected,
        Some(AutomationId::new("off")),
        "the pump that took the press did not wipe it"
    );
    assert_eq!(app.borrow().auto_calls.len(), 1);
    // The driver now has it selected and loading its history.
    {
        let mut a = app.borrow_mut();
        a.auto.page.select(&AutomationId::new("off"));
        a.auto.history.load = Load::Loading;
        a.changed = true;
    }
    host.pump();
    let page = &host.shell().automations;
    assert_eq!(page.page.selected, Some(AutomationId::new("off")));
    assert_eq!(page.history.load, Load::Loading);
    assert_eq!(app.borrow().auto_calls.len(), 1, "told once");
}

#[test]
fn open_in_approvals_goes_to_that_page_and_picks_the_request_without_a_call_to_the_driver() {
    let (mut host, app) = on_page();
    {
        let mut a = app.borrow_mut();
        a.queue = known(vec![request("ra"), request("rb")]);
        a.changed = true;
    }
    host.pump();
    host.shell_mut().automations_open_approval("rb");
    assert_eq!(host.shell().state.section, Section::Approvals);
    host.pump();
    let m = host.shell();
    assert_eq!(m.approvals.queue.selected(), Some("rb"));
    assert!(
        app.borrow().auto_calls.iter().all(|c| !matches!(
            c,
            AutomationsCall::Select(_) | AutomationsCall::DismissNotice
        )),
        "nothing of it is the automations driver's"
    );
    // A request that is no longer waiting is the Approvals page's to say.
    host.shell_mut().automations_open_approval("gone");
    host.pump();
    assert_ne!(host.shell().approvals.queue.selected(), Some("gone"));
}

#[test]
fn text_from_the_serve_is_clean_when_it_reaches_the_page() {
    let (mut host, app, _) = paged();
    let hostile = |s: &str| format!("\u{202e}{s}\u{0}\u{7}");
    let mut bad = job("x", &hostile("Nightly"), "active");
    bad.schedule = hostile("0 2 * * *");
    bad.next = hostile("tomorrow");
    bad.timezone = hostile("Europe/Paris");
    bad.folder = Some(hostile("/w/Invoices"));
    {
        let mut a = app.borrow_mut();
        a.auto = read(vec![bad]);
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    let row = &host.shell().automations.page.rows[0];
    let next = match &row.next {
        NextRun::At(text) => text.as_str(),
        other => panic!("an active job has a next run: {other:?}"),
    };
    assert!(
        next.contains("tomorrow"),
        "the text stays, cleaned: {next:?}"
    );
    let id = row.id.display();
    let texts = [
        ("name", row.name.as_str()),
        ("id", id.as_str()),
        ("schedule", row.schedule.expr()),
        ("schedule words", row.schedule.words().unwrap_or("")),
        ("timezone", row.timezone.as_str()),
        ("folder", row.folder.as_deref().unwrap_or("")),
        ("next", next),
    ];
    for (what, text) in texts {
        assert_clean(what, text);
    }
    assert!(row.folder.is_some(), "the folder is shown, cleaned");
}

#[test]
fn a_whole_round_the_list_arrives_a_switch_is_pressed_and_the_driver_answers() {
    let (mut host, app, _) = paged();
    open_page(&mut host);
    host.pump();
    assert!(host.shell().automations.page.rows.is_empty());
    {
        let mut a = app.borrow_mut();
        a.auto = two_jobs();
        a.automations = Badge::Count(1);
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().automations.page.rows.len(), 2);

    host.shell_mut()
        .automations_switch(&AutomationId::new("off"));
    host.pump();
    host.pump();
    assert_eq!(
        app.borrow().auto_calls,
        [AutomationsCall::SetEnabled {
            id: "off".into(),
            enabled: true
        }],
        "once"
    );
    {
        let mut a = app.borrow_mut();
        a.auto = read(vec![
            job("on", "Nightly", "active"),
            job("off", "Weekly", "active"),
        ]);
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().automations.page.counts(), (2, 0));
    assert_eq!(host.shell().state.automations_on, Badge::Count(2));
}
