//! The keyboard and the presses of the moments, through a real Rune runtime: a
//! moment adds at most one Tab stop (its button), the notice does not draw the
//! same button, the press sends once, the page's own stops go with a page that
//! is taken, and real Tab presses walk the order the shell makes.

mod common;

use common::{press, runtime, tab, Tree};
use rune::accesskit::Role;
use tole_desktop_model::{OwnerAction, ServeFailure, ServeState};
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::moment::keys;
use tole_rune_ui::{keys as shell_keys, scenes, ShellModel};

fn model(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

fn count(order: &[Stop], stop: &Stop) -> usize {
    order.iter().filter(|s| *s == stop).count()
}

/// The buttons of the tree that are named `label`.
fn buttons_named(tree: &Tree, label: &str) -> usize {
    (tree.with_role(Role::Button).into_iter())
        .filter(|n| tree.name(n).as_deref() == Some(label))
        .count()
}

#[test]
fn a_button_that_a_moment_draws_is_the_only_one_for_its_action_and_the_only_stop() {
    let m = model("moment-page-failed-button");
    let view = m.moment_view().unwrap();
    let tole_desktop_model::Next::Press { label, .. } = view.next else {
        panic!("the scene is for a button");
    };
    let order = focus::order(&m);
    assert_eq!(count(&order, &Stop::Moment), 1);
    assert_eq!(count(&order, &Stop::Notice), 0, "the notice drops its stop");
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    assert_eq!(buttons_named(&tree, label), 1, "one button on screen");
    assert!(tree.key(keys::ACTION).is_some());
    assert!(tree.key(shell_keys::NOTICE_ACTION).is_none());
    // The moment says the serve's words as its first line, so the notice is
    // not drawn: one status for one sentence.
    assert!(tree.key(shell_keys::NOTICE).is_none());
}

#[test]
fn a_press_on_the_moments_button_sends_one_owner_action_once() {
    let m = model("moment-page-failed-button");
    let want = ServeState::Failed(ServeFailure::GaveUp {
        attempts: 6,
        detail: String::new(),
    })
    .owner_action();
    assert_eq!(want, Some(OwnerAction::Retry));
    let mut rt = runtime(m);
    assert_eq!(rt.state.shell.take_owner_action(), None, "nothing yet");
    press(&mut rt, keys::ACTION);
    assert_eq!(rt.state.shell.take_owner_action(), want);
    assert_eq!(rt.state.shell.take_owner_action(), None, "once");
}

#[test]
fn with_no_app_behind_the_window_there_is_no_button_and_no_stop() {
    let m = model("moment-page-failed-no-app");
    let order = focus::order(&m);
    assert_eq!(
        count(&order, &Stop::Moment) + count(&order, &Stop::Notice),
        0
    );
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::ACTION).is_none());
    assert!(tree.key(shell_keys::NOTICE_ACTION).is_none());
}

#[test]
fn a_host_that_takes_no_part_keeps_the_notice_and_its_button() {
    // The same failure as a scene of the notice only: no moment is drawn, the
    // notice's button is the one button and one stop.
    let m = model("notice-failed");
    assert!(m.moments.is_none() && m.moment_view().is_none());
    let order = focus::order(&m);
    assert_eq!(count(&order, &Stop::Notice), 1);
    assert_eq!(count(&order, &Stop::Moment), 0);
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    assert!(tree.key(shell_keys::NOTICE_ACTION).is_some());
    assert!(tree.key(keys::ACTION).is_none() && tree.key(keys::PAGE).is_none());
}

#[test]
fn a_moment_that_takes_the_page_leaves_none_of_the_pages_stops() {
    let m = model("moment-page-stopped");
    for stop in focus::order(&m) {
        assert!(
            matches!(
                stop,
                Stop::Toggle | Stop::Section(_) | Stop::Sidebar(_) | Stop::Moment
            ),
            "{stop:?} is a stop of a page that is not drawn"
        );
    }
}

#[test]
fn a_card_leaves_the_pages_own_stops_where_they_were() {
    let m = model("moment-card-reconnecting");
    let order = focus::order(&m);
    assert!(order.iter().any(|s| matches!(s, Stop::Approvals(_))));
    assert_eq!(count(&order, &Stop::Moment), 0, "this card has no button");
}

fn walk(m: ShellModel) {
    let want: Vec<String> = focus::order(&m)
        .iter()
        .filter_map(|s| focus::key(s, &m))
        .collect();
    assert_eq!(want.len(), focus::order(&m).len(), "every stop has a key");
    let mut rt = runtime(m);
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    assert_eq!(seen, want);
    tab(&mut rt, false);
    let after = Tree::of(&rt).focused_key();
    assert!(
        after.is_none() || after.as_deref() == want.first().map(String::as_str),
        "an extra stop after the last: {after:?}"
    );
}

#[test]
fn real_tab_presses_walk_the_order_of_every_moment_scene_and_end_on_the_button() {
    for scene in scenes::all()
        .into_iter()
        .filter(|s| s.name.starts_with("moment-"))
    {
        let has_button = focus::order(&scene.model).contains(&Stop::Moment);
        walk(scene.model.clone());
        if has_button {
            let mut rt = runtime(scene.model);
            let last = focus::order(&rt.state.shell).len();
            for _ in 0..last {
                tab(&mut rt, false);
            }
            assert_eq!(
                Tree::of(&rt).focused_key().as_deref(),
                Some(keys::ACTION),
                "{}: the button is the last stop",
                scene.name
            );
        }
    }
}

#[test]
fn shift_tab_from_the_button_goes_back_to_the_last_stop_before_it() {
    let m = model("moment-page-failed-button");
    let order: Vec<String> = focus::order(&m)
        .iter()
        .filter_map(|s| focus::key(s, &m))
        .collect();
    let before = order[order.len() - 2].clone();
    let mut rt = runtime(m);
    common::focus(&mut rt, keys::ACTION);
    tab(&mut rt, true);
    assert_eq!(Tree::of(&rt).focused_key(), Some(before));
}

#[test]
fn a_moment_with_no_serve_state_behind_it_offers_no_press() {
    // A status with no serve state behind it has no owner action to press.
    let m = model("moment-page-unreachable");
    assert!(!focus::order(&m).contains(&Stop::Moment));
}
