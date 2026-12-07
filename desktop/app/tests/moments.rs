//! The first-setup and recovery moments in the live window, through the real
//! hooks and pump against a double: a stopped or failed serve shows the page,
//! the button sends one owner action once, a recovery removes the page or the
//! card, a stale card names the lists in the model's words, a source the host
//! cannot report is left out of the reads, and a quiet pump asks nothing of the
//! drivers.

mod common;

use common::{host, listed, paged, past, running, Handle};
use rune::accesskit::{Action as A11y, Node, TreeUpdate};
use rune::{Env, Runtime};
use std::time::Duration;
use tole_desktop::driver::automations::AutomationsView;
use tole_desktop_model::strings::moments as words;
use tole_desktop_model::{
    Load, Moment, OwnerAction, Placement, Read, ReadSource, ServeFailure, ServeState, SessionIndex,
    SkillsPane,
};
use tole_rune_app::host::{view, LiveHost};
use tole_rune_app::live::Slot;
use tole_rune_app::pages::Pages;
use tole_rune_app::run;
use tole_rune_ui::moment::keys;
use tole_rune_ui::{keys as shell_keys, Host};

const VIEWPORT: (f32, f32) = (1200.0, 780.0);

/// A window on a host whose pages are connected to a double with a ready serve.
fn window() -> (Runtime<LiveHost>, Handle) {
    let (host, app, _) = paged();
    let mut rt = Runtime::new(host, view, VIEWPORT, Env::new(true, 1.0));
    rt.set_full_keyboard_access(true);
    rt.set_tab_visits_controls(true);
    frames(&mut rt);
    (rt, app)
}

fn frames(rt: &mut Runtime<LiveHost>) {
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
}

fn poll(rt: &mut Runtime<LiveHost>) -> bool {
    let dirty = rt.update_if(|host, tx| run::poll(host, 0.0, tx));
    frames(rt);
    dirty
}

fn node<'a>(tree: &'a TreeUpdate, key: &str) -> Option<&'a Node> {
    tree.nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(key))
        .map(|(_, n)| n)
}

fn click(rt: &mut Runtime<LiveHost>, key: &str) {
    assert!(
        rt.accessibility_action(key, A11y::Click, None),
        "no element keyed {key} took the click"
    );
    frames(rt);
}

fn say(app: &Handle, serve: ServeState) {
    let mut a = app.borrow_mut();
    a.serve = serve;
    a.changed = true;
}

fn start_failed() -> ServeState {
    ServeState::Failed(ServeFailure::StartFailed {
        detail: "no port".into(),
    })
}

fn moment(rt: &Runtime<LiveHost>) -> Option<Moment> {
    rt.state.shell().moment_view().map(|v| v.moment)
}

#[test]
fn a_stopped_serve_shows_the_page_and_a_failed_one_the_page_with_its_button() {
    let (mut rt, app) = window();
    say(&app, ServeState::Stopped);
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    assert_eq!(moment(&rt), Some(Moment::Stopped));
    assert!(node(&tree, keys::PAGE).is_some(), "the page is the moment");
    assert!(
        node(&tree, shell_keys::HOME_START).is_none(),
        "not the home page"
    );
    assert!(
        node(&tree, keys::ACTION).is_none(),
        "the owner restarts by hand"
    );
    assert!(node(&tree, keys::WORDS).is_some(), "the step is in words");

    say(&app, start_failed());
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    assert_eq!(moment(&rt), Some(Moment::Failed));
    assert!(node(&tree, keys::PAGE).is_some());
    assert!(node(&tree, keys::ACTION).is_some());
}

#[test]
fn the_button_sends_exactly_one_owner_action_and_no_second_button_is_drawn() {
    let (mut rt, app) = window();
    say(&app, start_failed());
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    assert!(
        node(&tree, shell_keys::NOTICE_ACTION).is_none(),
        "one button"
    );
    click(&mut rt, keys::ACTION);
    assert!(poll(&mut rt));
    poll(&mut rt);
    poll(&mut rt);
    assert_eq!(app.borrow().owner_actions, [OwnerAction::Retry], "once");
    assert_eq!(
        app.borrow()
            .log
            .iter()
            .filter(|l| l.starts_with("owner_action"))
            .count(),
        1
    );
}

#[test]
fn a_refused_sign_in_offers_the_restart_and_a_missing_binary_offers_nothing_to_press() {
    let (mut rt, app) = window();
    say(
        &app,
        ServeState::Failed(ServeFailure::CredentialUnavailable),
    );
    poll(&mut rt);
    assert_eq!(moment(&rt), Some(Moment::NotSignedIn));
    click(&mut rt, keys::ACTION);
    poll(&mut rt);
    assert_eq!(app.borrow().owner_actions, [OwnerAction::RestartServe]);

    say(&app, ServeState::Failed(ServeFailure::BinaryNotFound));
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    assert_eq!(moment(&rt), Some(Moment::Failed));
    assert!(
        node(&tree, keys::ACTION).is_none() && node(&tree, shell_keys::NOTICE_ACTION).is_none()
    );
}

#[test]
fn a_recovery_to_ready_removes_the_page_and_the_card() {
    let (mut rt, app) = window();
    say(&app, start_failed());
    poll(&mut rt);
    assert!(node(&rt.accessibility_tree(), keys::PAGE).is_some());
    say(&app, running());
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    assert_eq!(moment(&rt), None);
    assert!(node(&tree, keys::PAGE).is_none() && node(&tree, shell_keys::NOTICE).is_none());
    assert!(
        node(&tree, shell_keys::HOME_START).is_some(),
        "the page is back"
    );

    // A restart in progress is a card above the page, which stays.
    say(
        &app,
        ServeState::Restarting {
            attempt: 1,
            retry_in: Duration::from_secs(3),
        },
    );
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    assert_eq!(
        rt.state.shell().moment_view().unwrap().placement(),
        Placement::Card
    );
    assert!(node(&tree, keys::CARD).is_some() && node(&tree, keys::PAGE).is_none());
    assert!(
        node(&tree, shell_keys::HOME_START).is_some(),
        "the page stays"
    );
    say(&app, running());
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    assert!(node(&tree, keys::CARD).is_none());
}

#[test]
fn a_stale_card_names_the_lists_in_the_models_words_and_goes_when_they_are_read_again() {
    let (mut rt, app) = window();
    {
        let mut a = app.borrow_mut();
        a.index = SessionIndex::unreachable();
        a.queue_failures = 3;
        let mut pane = SkillsPane::default();
        pane.page.skills_failed("down");
        pane.page.tools_loaded(vec![], vec![], false);
        a.skills_pane = Some(pane);
        let mut jobs = AutomationsView::not_loaded();
        jobs.page.load = Load::Ready;
        jobs.left_out = 2;
        a.auto = jobs;
        a.changed = true;
    }
    poll(&mut rt);
    let view = rt.state.shell().moment_view().expect("a moment");
    assert_eq!(view.placement(), Placement::Card);
    assert_eq!(
        view.lines[0],
        format!(
            "{}Tasks, Approvals, Skills and tools",
            words::STALE_FAILED_PREFIX
        )
    );
    // The automations were read in part (two jobs left out): the model knows
    // it, and the card does not name them.
    assert_eq!(
        view.lines,
        [view.lines[0].clone(), words::STALE_NOTE.to_owned()]
    );
    let reads = rt.state.shell().moments.clone().expect("reads");
    assert_eq!(reads.of(Read::Partial), [ReadSource::Automations]);
    let tree = rt.accessibility_tree();
    let card = node(&tree, keys::CARD).expect("the card");
    assert_eq!(card.label(), Some(view.label().as_str()));
    // Read again, whole: the card is gone.
    {
        let mut a = app.borrow_mut();
        a.index = listed(vec![past("sess-1", 1_000)]);
        a.queue_failures = 0;
        a.skills_pane = None;
        a.auto = AutomationsView::not_loaded();
        a.changed = true;
    }
    poll(&mut rt);
    assert_eq!(moment(&rt), None);
    assert!(node(&rt.accessibility_tree(), keys::CARD).is_none());
}

#[test]
fn a_list_not_read_yet_is_not_stale_and_a_source_that_cannot_report_is_left_out() {
    let (mut host, app, _) = paged();
    app.borrow_mut().changed = true;
    host.pump();
    let reads = host.shell().moments.clone().expect("the host takes part");
    for read in [Read::Failed, Read::Partial, Read::Reading, Read::Current] {
        assert!(reads.of(read).is_empty(), "{read:?}: {:?}", reads.of(read));
    }
    // Nothing was read: said so, which no moment takes for a failure; the
    // double has no Skills page, so that source is not in the reads at all.
    assert_eq!(
        reads.of(Read::NotRead),
        [
            ReadSource::Tasks,
            ReadSource::Approvals,
            ReadSource::Automations
        ]
    );
    assert!(host.shell().moment_view().is_none(), "nothing to say");
}

#[test]
fn a_quiet_pump_asks_no_driver_and_a_pump_with_a_change_asks_each_once() {
    let (mut host, app, _) = paged();
    app.borrow_mut().changed = true;
    host.pump();
    let after_first = app.borrow().driver_reads;
    assert!(after_first >= 3, "the first pump reads: {after_first}");
    for _ in 0..3 {
        let pump = host.pump();
        assert!(!pump.dirty, "a quiet pump draws nothing");
    }
    assert_eq!(app.borrow().driver_reads, after_first, "and asks nothing");
    app.borrow_mut().changed = true;
    host.pump();
    let asked = app.borrow().driver_reads - after_first;
    assert!((3..=6).contains(&asked), "{asked} reads for one change");
}

#[test]
fn while_the_serve_is_not_ready_no_driver_is_asked_for_its_read() {
    let (mut host, app, _) = paged();
    say(&app, ServeState::Stopped);
    host.pump();
    assert_eq!(app.borrow().driver_reads, 0);
    say(&app, running());
    host.pump();
    assert!(app.borrow().driver_reads > 0);
}

#[test]
fn a_host_with_no_pages_reports_no_failure_and_still_draws_the_page_of_its_serve() {
    let (mut host, app, _) = host();
    say(&app, ServeState::Stopped);
    host.pump();
    let view = host.shell().moment_view().expect("the stopped page");
    assert_eq!(view.moment, Moment::Stopped);
    assert_eq!(
        host.shell().moments,
        Some(tole_desktop_model::Reads::none())
    );
}

#[test]
fn an_app_that_could_not_start_draws_the_failed_page_with_no_button() {
    let host = LiveHost::unstarted(common::boot_shell(), Slot::new(), "no tole here".into())
        .with_pages(Box::new(Pages::new()));
    let mut rt = Runtime::new(host, view, VIEWPORT, Env::new(true, 1.0));
    frames(&mut rt);
    assert_eq!(moment(&rt), Some(Moment::Failed));
    let tree = rt.accessibility_tree();
    assert!(node(&tree, keys::PAGE).is_some());
    assert!(
        node(&tree, keys::ACTION).is_none(),
        "nothing to press it on"
    );
    assert!(node(&tree, shell_keys::NOTICE_ACTION).is_none());
}
