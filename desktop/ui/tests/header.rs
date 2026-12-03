//! The header and the page frame through the accessibility tree, and the Tab
//! order of what commit one draws: the sidebar toggle, then the rail's six
//! sections, in the order the model defines.

mod common;

use common::{press, runtime, tab, Tree};
use rune::accesskit::Role;
use tole_desktop_model::{strings, Action, Section, ShellState};
use tole_rune_ui::{focus, keys, ShellModel};

fn preview() -> ShellModel {
    ShellModel::new(ShellState::placeholder())
}

#[test]
fn the_header_is_a_banner_and_its_title_is_the_last_crumb_as_a_level_one_heading() {
    let rt = runtime(preview());
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(keys::HEADER).expect("header").role(), Role::Banner);
    let crumbs = rt.state.shell.state.breadcrumb();
    let last = crumbs.last().expect("a crumb").to_string();
    let title = tree.key(keys::PAGE_TITLE).expect("the page title");
    assert_eq!(title.role(), Role::Heading);
    // Rune stores a heading's level less one in the tree (level 1 reads 0).
    assert_eq!(title.level(), Some(0));
    assert_eq!(tree.name(title), Some(last.clone()));
    // The main region is named by the same words.
    let main = tree.key(keys::MAIN).expect("main");
    assert_eq!(main.role(), Role::Main);
    assert_eq!(tree.name(main), Some(last));
}

#[test]
fn the_title_follows_the_section() {
    let mut rt = runtime(preview());
    for section in [Section::Approvals, Section::Automations] {
        press(&mut rt, &keys::section(section));
        let tree = Tree::of(&rt);
        let name = tree.name_of(keys::PAGE_TITLE).unwrap();
        assert_eq!(name, strings::section_label(section));
    }
}

#[test]
fn the_sidebar_toggle_is_a_button_named_by_the_model_and_a_press_flips_its_name() {
    let mut rt = runtime(preview());
    let before = rt.state.shell.state.sidebar_toggle_label();
    let tree = Tree::of(&rt);
    let toggle = tree.key(keys::SIDEBAR_TOGGLE).expect("toggle");
    assert_eq!(toggle.role(), Role::Button);
    assert_eq!(tree.name(toggle).as_deref(), Some(before));
    press(&mut rt, keys::SIDEBAR_TOGGLE);
    let after = rt.state.shell.state.sidebar_toggle_label();
    assert_ne!(before, after);
    assert_eq!(
        Tree::of(&rt).name_of(keys::SIDEBAR_TOGGLE).as_deref(),
        Some(after)
    );
}

#[test]
fn tab_visits_the_toggle_then_the_six_sections_in_the_models_order() {
    let mut rt = runtime(preview());
    // The first stops of the model's order; tests/focus_order.rs walks all of it.
    let expected: Vec<String> = focus::order(&rt.state.shell)
        .iter()
        .take(1 + Section::ALL.len())
        .filter_map(|s| focus::key(s, &rt.state.shell))
        .collect();
    assert_eq!(
        expected.first().map(String::as_str),
        Some(keys::SIDEBAR_TOGGLE)
    );
    let mut visited = Vec::new();
    for _ in 0..expected.len() {
        tab(&mut rt, false);
        visited.push(Tree::of(&rt).focused_key().expect("a focused element"));
    }
    assert_eq!(visited, expected);
    // Shift+Tab walks it back.
    tab(&mut rt, true);
    assert_eq!(
        Tree::of(&rt).focused_key().as_deref(),
        Some(expected[expected.len() - 2].as_str())
    );
}

#[test]
fn a_hidden_sidebar_keeps_the_toggle_and_the_rail_reachable() {
    let mut m = preview();
    m.dispatch(Action::ToggleSidebar);
    let mut rt = runtime(m);
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::SIDEBAR).is_none());
    assert!(tree.key(keys::SIDEBAR_TOGGLE).is_some());
    for section in Section::ALL {
        assert!(
            tree.key(&keys::section(section)).is_some(),
            "no rail tile for {section:?}"
        );
    }
    // Tab reaches the toggle and every tile, and no stop of the list.
    let want: Vec<String> = focus::order(&rt.state.shell)
        .iter()
        .filter_map(|s| focus::key(s, &rt.state.shell))
        .collect();
    let mut visited = Vec::new();
    for _ in 0..want.len() {
        tab(&mut rt, false);
        visited.push(Tree::of(&rt).focused_key().expect("a focused element"));
    }
    assert_eq!(visited, want);
    assert!(visited.iter().any(|k| k == keys::SIDEBAR_TOGGLE));
    for section in Section::ALL {
        assert!(
            visited.contains(&keys::section(section)),
            "Tab does not reach {section:?}"
        );
    }
    assert!(!visited.iter().any(|k| k == keys::SEARCH_INPUT));
}
