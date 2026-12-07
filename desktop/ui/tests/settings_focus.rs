//! The keyboard order of the Settings pages: the toggle, the rail with the
//! gear after the sections, the list, then the page's own stops (the groups,
//! "Read again", and the helpers when that group is open), from the model's
//! `SettingsState::stops`. Real Tab presses through a Rune runtime visit them
//! in that order and nowhere else.

mod common;

use common::{focus as focus_on, press, runtime, tab, Tree};
use tole_desktop_model::settings::{Group, SettingsStop};
use tole_desktop_model::{Section, SidebarStop};
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::settings::keys;
use tole_rune_ui::{keys as shell_keys, scenes, ShellModel};

fn scene(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

fn expected(m: &ShellModel) -> Vec<String> {
    focus::order(m)
        .iter()
        .filter_map(|s| focus::key(s, m))
        .collect()
}

fn walk(name: &str) -> (Vec<String>, Vec<String>) {
    let m = scene(name);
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
        "{name}: an extra stop after the last: {after:?}"
    );
    (seen, want)
}

#[test]
fn tab_walks_the_models_order_on_every_group() {
    for name in [
        "settings-general",
        "settings-safety",
        "settings-helpers",
        "settings-usage",
        "settings-advanced",
        "settings-helpers-empty",
        "settings-helpers-many",
        "settings-general-unread",
    ] {
        let (seen, want) = walk(name);
        assert_eq!(seen, want, "{name}");
    }
}

#[test]
fn the_settings_tile_ends_the_rail_and_the_pages_stops_come_last() {
    let m = scene("settings-helpers");
    let order = focus::order(&m);
    let tile = order
        .iter()
        .position(|s| *s == Stop::Section(Section::Settings))
        .unwrap();
    let last_section = order
        .iter()
        .rposition(|s| matches!(s, Stop::Section(_)))
        .unwrap();
    let first_list = order
        .iter()
        .position(|s| matches!(s, Stop::Sidebar(SidebarStop::Search)))
        .unwrap();
    assert_eq!(tile, last_section, "Settings is the rail's last tile");
    assert_eq!(first_list, tile + 1);
    let page: Vec<_> = order
        .iter()
        .filter_map(|s| match s {
            Stop::Settings(s) => Some(*s),
            _ => None,
        })
        .collect();
    assert_eq!(page, m.settings.page.stops(), "the model's own list");
    let first_page = order
        .iter()
        .position(|s| matches!(s, Stop::Settings(_)))
        .unwrap();
    assert!(order[first_page..]
        .iter()
        .all(|s| matches!(s, Stop::Settings(_))));
    // Groups first, then Read again, then the helpers.
    assert_eq!(page[0], SettingsStop::Group(Group::General));
    assert!(page.contains(&SettingsStop::Refresh));
    assert!(page.contains(&SettingsStop::Helper(0)));
}

#[test]
fn a_page_that_is_closed_adds_no_stop_but_the_tile() {
    let mut m = scene("settings-general");
    m.toggle_settings();
    assert!(!focus::order(&m)
        .iter()
        .any(|s| matches!(s, Stop::Settings(_))));
    assert!(focus::order(&m).contains(&Stop::Section(Section::Settings)));
}

#[test]
fn the_helper_stops_follow_the_list_the_serve_gave() {
    let m = scene("settings-helpers");
    let n = m.settings.page.helper_list().len();
    assert_eq!(n, 3);
    let stops = m.settings.page.stops();
    for i in 0..n {
        assert!(stops.contains(&SettingsStop::Helper(i)));
    }
    assert!(!stops.contains(&SettingsStop::Helper(n)));
    let none = scene("settings-helpers-empty").settings.page.stops();
    assert!(!none.iter().any(|s| matches!(s, SettingsStop::Helper(_))));
}

#[test]
fn shift_tab_from_the_first_page_stop_goes_back_to_the_list_and_forward_again() {
    let mut rt = runtime(scene("settings-general"));
    focus_on(&mut rt, &keys::group(Group::General));
    tab(&mut rt, true);
    let before = Tree::of(&rt).focused_key().unwrap();
    assert_ne!(before, keys::group(Group::General), "Shift+Tab moved");
    let order = expected(&rt.state.shell);
    let at = order.iter().position(|k| *k == keys::group(Group::General));
    assert_eq!(
        Some(&before),
        at.and_then(|i| i.checked_sub(1)).map(|i| &order[i]),
        "the stop before the first group is the list's last"
    );
    tab(&mut rt, false);
    assert_eq!(
        Tree::of(&rt).focused_key().as_deref(),
        Some(keys::group(Group::General).as_str())
    );
}

#[test]
fn the_order_after_a_group_press_is_the_models_for_that_group() {
    let mut rt = runtime(scene("settings-general"));
    press(&mut rt, &keys::group(Group::Helpers));
    let want = expected(&rt.state.shell);
    assert!(want.contains(&keys::helper(0)));
    focus_on(&mut rt, shell_keys::SIDEBAR_TOGGLE);
    let mut seen = vec![shell_keys::SIDEBAR_TOGGLE.to_owned()];
    for _ in 1..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    assert_eq!(seen, want);
    // And a section press puts the order back to the section's.
    press(&mut rt, &shell_keys::section(Section::Approvals));
    assert!(!expected(&rt.state.shell).contains(&keys::REFRESH.to_owned()));
}
