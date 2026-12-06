//! The keyboard order of the Skills and Connected tools page: the two tabs and
//! Refresh come from the model's own order (`ShellState::tab_order`), after the
//! toggle, the rail and the list, and real Tab presses through a Rune runtime
//! visit them in that order and nowhere else.

mod common;

use common::{focus as focus_on, runtime, settle, tab, Tree};
use rune::{Key, KeyEvent, Mods};
use tole_desktop_model::{Action, FocusTarget, Section, Tab};
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::skills::keys;
use tole_rune_ui::{scenes, ShellModel};

fn scene(name: &str) -> scenes::Scene {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
}

/// The page's stops in the model's order.
fn page_stops(m: &ShellModel) -> Vec<FocusTarget> {
    focus::order(m)
        .into_iter()
        .filter_map(|s| match s {
            Stop::Page(t) => Some(t),
            _ => None,
        })
        .collect()
}

#[test]
fn the_page_adds_its_two_tabs_and_refresh_after_the_list_in_the_models_order() {
    let m = scene("skills-tab-review").model;
    assert_eq!(
        page_stops(&m),
        [
            FocusTarget::SkillsTab(Tab::Skills),
            FocusTarget::SkillsTab(Tab::ConnectedTools),
            FocusTarget::SkillsRefresh
        ]
    );
    // The model's own order ends with the same three.
    let model = m.state.tab_order();
    assert_eq!(model[model.len() - 3..], page_stops(&m)[..]);
    // The keys are the page's: a tab per `Tab::ALL`, then Refresh.
    // The copy buttons of the cards come after them (`skills_copy.rs`).
    let order: Vec<Stop> = focus::order(&m)
        .into_iter()
        .filter(|s| !matches!(s, Stop::SkillsCopy(_)))
        .collect();
    let keys_of: Vec<String> = order
        .iter()
        .rev()
        .take(3)
        .rev()
        .filter_map(|s| focus::key(s, &m))
        .collect();
    assert_eq!(
        keys_of,
        [
            keys::tab(Tab::Skills),
            keys::tab(Tab::ConnectedTools),
            keys::REFRESH.to_owned()
        ]
    );
    // Another section has none of them.
    let mut other = m.clone();
    other.dispatch(Action::SelectSection(Section::Approvals));
    assert!(page_stops(&other).is_empty());
}

fn walk(m: ShellModel) {
    let want: Vec<String> = focus::order(&m)
        .iter()
        .filter_map(|s| focus::key(s, &m))
        .collect();
    assert_eq!(
        want.len(),
        focus::order(&m).len(),
        "every stop has a key the page sets"
    );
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
fn tab_walks_the_whole_shell_and_ends_on_the_tabs_and_refresh_of_every_state_of_the_page() {
    for name in [
        "skills-tab-review",
        "skills-tab-failed",
        "tools-tab-table",
        "skills-tab-not-read",
        "skills-tab-hostile",
    ] {
        walk(scene(name).model);
    }
}

#[test]
fn a_hidden_sidebar_keeps_the_page_stops() {
    let mut m = scene("skills-tab-review").model;
    m.dispatch(Action::ToggleSidebar);
    assert_eq!(page_stops(&m).len(), 3);
    walk(m);
}

#[test]
fn the_focus_scenes_hold_focus_on_the_control_that_real_tab_presses_reach() {
    for (name, want) in [
        ("skills-focus-first-tab", keys::tab(Tab::Skills)),
        ("skills-focus-refresh", keys::REFRESH.to_owned()),
    ] {
        let scene = scene(name);
        assert_eq!(scene.focus.as_deref(), Some(want.as_str()), "{name}");
        let mut rt = runtime(scene.model.clone());
        assert!(Tree::of(&rt).key(&want).is_some(), "{name}: no element");
        // The presses that reach the control: its place in the shell's order.
        let order = focus::order(&rt.state.shell);
        let presses = order
            .iter()
            .position(|s| focus::key(s, &rt.state.shell).as_deref() == Some(want.as_str()))
            .map(|at| at + 1)
            .unwrap_or_else(|| panic!("{name}: {want} is not in the shell's order"));
        for _ in 0..presses {
            tab(&mut rt, false);
        }
        assert_eq!(
            Tree::of(&rt).focused_key().as_deref(),
            Some(want.as_str()),
            "{name}: focus after {presses} tabs"
        );
    }
    assert!(scene("skills-tab-review").focus.is_none());
}

#[test]
fn shift_tab_from_refresh_goes_back_to_the_last_tab() {
    let mut rt = runtime(scene("skills-tab-review").model);
    focus_on(&mut rt, keys::REFRESH);
    tab(&mut rt, true);
    assert_eq!(
        Tree::of(&rt).focused_key(),
        Some(keys::tab(Tab::ConnectedTools))
    );
    tab(&mut rt, true);
    assert_eq!(Tree::of(&rt).focused_key(), Some(keys::tab(Tab::Skills)));
}

fn space(rt: &mut rune::Runtime<common::App>) {
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    settle(rt);
}

#[test]
fn space_on_a_focused_tab_selects_it_and_space_on_refresh_asks_for_a_read() {
    let mut rt = runtime(scene("skills-tab-review").model);
    focus_on(&mut rt, &keys::tab(Tab::ConnectedTools));
    space(&mut rt);
    assert_eq!(rt.state.shell.skills.pane.page.tab, Tab::ConnectedTools);
    focus_on(&mut rt, keys::REFRESH);
    assert!(!rt.state.shell.take_skills_refresh());
    space(&mut rt);
    assert!(rt.state.shell.take_skills_refresh());
}
