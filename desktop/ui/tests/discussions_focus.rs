//! The keyboard order of the Discussions page: real Tab presses through a Rune
//! runtime, compared with the order the model defines
//! (`DiscussionsPage::stops`: New and Refresh, each row, then the form's
//! fields and choices or the report's buttons), after the rail, the list and
//! the serve's notice, and with Enter and Space doing what a press does.

mod common;

use common::{focus as focus_on, runtime, tab, Tree};
use rune::{Key, KeyEvent, Mods};
use tole_desktop_model::discussions::{DiscussionStop, DiscussionsCall, StartGate};
use tole_desktop_model::{Action, Section};
use tole_rune_ui::discussions::{fixtures, keys, scenes};
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::scenes::Scene;
use tole_rune_ui::ShellModel;

fn page_scenes() -> Vec<Scene> {
    tole_rune_ui::scenes::all()
        .into_iter()
        .filter(|s| s.name.starts_with("discussions-"))
        .collect()
}

/// The keys Tab must visit, in the model's order.
fn expected(m: &ShellModel) -> Vec<String> {
    let order = focus::order(m);
    let keys: Vec<String> = order.iter().filter_map(|s| focus::key(s, m)).collect();
    assert_eq!(keys.len(), order.len(), "a stop has no key: {order:?}");
    keys
}

/// Tabs through the whole shell and returns the focused key after each press.
fn walk(m: ShellModel) -> (Vec<String>, Vec<String>) {
    let want = expected(&m);
    let mut rt = runtime(m);
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    tab(&mut rt, false);
    let after = Tree::of(&rt).focused_key();
    assert!(
        after.is_none() || after.as_deref() == want.first().map(String::as_str),
        "an extra stop after the last: {after:?}"
    );
    (seen, want)
}

#[test]
fn every_scene_of_the_page_is_walked_by_tab_in_the_models_order() {
    let all = page_scenes();
    assert!(all.len() >= 12, "the page's scenes are registered");
    for scene in all {
        let (seen, want) = walk(scene.model.clone());
        assert_eq!(seen, want, "{}", scene.name);
        assert!(want.iter().all(|k| !k.is_empty()), "{}", scene.name);
    }
}

#[test]
fn the_pages_stops_are_the_models_own_and_come_after_the_rail_and_the_list() {
    let m = scenes::filling(fixtures::read(), true);
    let order = focus::order(&m);
    let first = order
        .iter()
        .position(|s| matches!(s, Stop::Discussion(_)))
        .expect("the page's stops");
    assert!(order[..first]
        .iter()
        .all(|s| !matches!(s, Stop::Discussion(_))));
    assert!(order[first..]
        .iter()
        .all(|s| matches!(s, Stop::Discussion(_))));
    let ours: Vec<DiscussionStop> = order
        .iter()
        .filter_map(|s| match s {
            Stop::Discussion(d) => Some(d.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        ours,
        m.discussions.page.stops(),
        "the model's list, untouched"
    );
    assert_eq!(ours[0], DiscussionStop::New);
    assert_eq!(ours[1], DiscussionStop::Refresh);
    assert_eq!(ours.last(), Some(&DiscussionStop::Start));
}

#[test]
fn start_is_a_stop_exactly_while_the_model_says_it_is_ready() {
    let m = scenes::filling(fixtures::read(), false);
    assert_ne!(m.discussions.page.start_gate(), StartGate::Ready);
    let order = focus::order(&m);
    assert!(!order.contains(&Stop::Discussion(DiscussionStop::Start)));
    assert!(order.contains(&Stop::Discussion(DiscussionStop::Estimate)));
    let m = scenes::filling(fixtures::read(), true);
    assert!(focus::order(&m).contains(&Stop::Discussion(DiscussionStop::Start)));
}

#[test]
fn the_reports_buttons_are_stops_only_where_the_model_allows_them() {
    let m = scenes::reporting(fixtures::read(), fixtures::paused());
    let order = focus::order(&m);
    assert!(order.contains(&Stop::Discussion(DiscussionStop::Stop)));
    assert!(order.contains(&Stop::Discussion(DiscussionStop::Resume)));
    let m = scenes::reporting(fixtures::read(), fixtures::finished());
    let order = focus::order(&m);
    assert!(!order.contains(&Stop::Discussion(DiscussionStop::Stop)));
    assert!(!order.contains(&Stop::Discussion(DiscussionStop::Resume)));
}

#[test]
fn another_section_has_none_of_the_pages_stops() {
    let mut m = scenes::filling(fixtures::read(), true);
    m.dispatch(Action::SelectSection(Section::Approvals));
    assert!(!focus::order(&m)
        .iter()
        .any(|s| matches!(s, Stop::Discussion(_))));
}

#[test]
fn a_hidden_sidebar_keeps_the_pages_stops_and_the_walk_still_agrees() {
    let mut m = scenes::filling(fixtures::read(), true);
    m.dispatch(Action::ToggleSidebar);
    let (seen, want) = walk(m);
    assert_eq!(seen, want);
}

#[test]
fn shift_tab_from_the_first_stop_of_the_page_goes_back_to_the_one_before() {
    let m = scenes::shell(fixtures::read());
    let before = focus::order(&m)
        .iter()
        .rev()
        .find(|s| !matches!(s, Stop::Discussion(_)))
        .and_then(|s| focus::key(s, &m))
        .unwrap();
    let mut rt = runtime(m);
    focus_on(&mut rt, keys::NEW);
    tab(&mut rt, true);
    assert_eq!(
        Tree::of(&rt).focused_key().as_deref(),
        Some(before.as_str())
    );
}

#[test]
fn enter_on_a_focused_row_and_space_on_a_choice_do_what_a_press_does() {
    let mut rt = runtime(scenes::shell(fixtures::read()));
    focus_on(&mut rt, &keys::row(1));
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    common::settle(&mut rt);
    assert_eq!(
        rt.state.shell.take_discussions_call(),
        Some(DiscussionsCall::Select(Some(fixtures::id("pick-tool"))))
    );
    let mut rt = runtime(scenes::filling(fixtures::read(), false));
    focus_on(&mut rt, &keys::helper(0));
    rt.key(KeyEvent {
        key: Key::Text(" ".to_owned()),
        mods: Mods::default(),
    });
    common::settle(&mut rt);
    assert!(!rt
        .state
        .shell
        .discussions
        .page
        .form
        .chosen
        .contains(&"planner".to_owned()));
}
