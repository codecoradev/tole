//! The Settings pages through a real Rune runtime: the gear opens and closes
//! them, the groups are pressed in the navigation, "Read again" records one
//! request, every scene draws, and no control changes a setting.

mod common;

use common::{press, runtime, Tree};
use rune::accesskit::{Node, NodeId, Role};
use tole_desktop_model::settings::Group;
use tole_desktop_model::{strings, Section};
use tole_rune_ui::keys as shell_keys;
use tole_rune_ui::settings::keys;
use tole_rune_ui::{scenes, ShellModel};

/// The rail tile that opens the Settings.
fn settings_tile() -> String {
    shell_keys::section(Section::Settings)
}

fn scene(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

fn closed() -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.model.task.shown().is_none() && !s.model.settings_open())
        .expect("a scene without the Settings")
        .model
}

/// The nodes of the Settings page only (the shell around it has its own
/// search field and tabs).
fn page_nodes(tree: &Tree) -> Vec<&Node> {
    let by_id = |id: NodeId| tree.0.nodes.iter().find(|(i, _)| *i == id).map(|(_, n)| n);
    let root = tree
        .0
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(keys::PAGE))
        .map(|(i, _)| *i)
        .expect("the Settings page");
    let mut out = Vec::new();
    let mut todo = vec![root];
    while let Some(id) = todo.pop() {
        if let Some(n) = by_id(id) {
            out.push(n);
            todo.extend(n.children().iter().copied());
        }
    }
    out
}

fn settings_scenes() -> Vec<scenes::Scene> {
    scenes::all()
        .into_iter()
        .filter(|s| s.name.starts_with("settings-"))
        .collect()
}

#[test]
fn there_is_a_scene_for_every_group_and_the_three_boards() {
    let names: Vec<_> = settings_scenes().iter().map(|s| s.name).collect();
    for n in [
        "settings-general",
        "settings-safety",
        "settings-helpers",
        "settings-usage",
        "settings-advanced",
    ] {
        assert!(names.contains(&n), "{n}");
    }
    let boards: Vec<_> = settings_scenes().iter().map(|s| s.board).collect();
    for b in ["s9-settings.png", "s10-general.png", "s16-helpers.png"] {
        assert!(boards.contains(&b), "{b}");
    }
}

#[test]
fn every_scene_draws_its_title_and_its_navigation() {
    for s in settings_scenes() {
        let group = s.model.settings.page.group();
        let rt = runtime(s.model);
        let tree = Tree::of(&rt);
        assert!(tree.key(keys::PAGE).is_some(), "{}: the page", s.name);
        assert!(tree.key(keys::NAV).is_some(), "{}: the nav", s.name);
        assert_eq!(
            tree.name_of(&keys::group(group)).as_deref(),
            Some(group.label()),
            "{}",
            s.name
        );
        let tabs: Vec<_> = page_nodes(&tree)
            .into_iter()
            .filter(|n| n.role() == Role::Tab)
            .collect();
        assert_eq!(
            tabs.len(),
            Group::ALL.len(),
            "{}: one tab per group",
            s.name
        );
        assert!(
            tree.key(keys::REFRESH).is_some(),
            "{}: Read again is there",
            s.name
        );
        assert!(tree.words().len() > 8, "{}: it said something", s.name);
    }
}

#[test]
fn the_settings_tile_opens_the_pages_and_a_second_press_gives_the_area_back() {
    let mut rt = runtime(closed());
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(&settings_tile()).as_deref(),
        Some(strings::section_label(Section::Settings))
    );
    assert!(tree.key(keys::PAGE).is_none());
    press(&mut rt, &settings_tile());
    assert!(rt.state.shell.settings_open());
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::PAGE).is_some());
    // The rail marks the Settings and no section as the open one.
    assert!(tree.key(&settings_tile()).unwrap().toggled().is_some());
    press(&mut rt, &settings_tile());
    assert!(!rt.state.shell.settings_open());
    assert!(Tree::of(&rt).key(keys::PAGE).is_none());
}

#[test]
fn a_section_of_the_rail_takes_the_area_back_from_the_settings() {
    let mut rt = runtime(scene("settings-general"));
    assert!(Tree::of(&rt).key(keys::PAGE).is_some());
    press(&mut rt, &tole_rune_ui::keys::section(Section::Approvals));
    assert!(!rt.state.shell.settings_open());
    assert_eq!(rt.state.shell.state.section, Section::Approvals);
    assert!(Tree::of(&rt).key(keys::PAGE).is_none());
}

#[test]
fn a_group_in_the_navigation_changes_the_page() {
    let mut rt = runtime(scene("settings-general"));
    for g in Group::ALL {
        press(&mut rt, &keys::group(g));
        assert_eq!(rt.state.shell.settings.page.group(), g);
        let tree = Tree::of(&rt);
        assert_eq!(rt.state.shell.breadcrumb()[2], g.label());
        assert!(
            tree.name_of(keys::TITLE).is_some() || g == Group::Helpers,
            "{g:?}: a title"
        );
    }
}

#[test]
fn read_again_records_one_request_however_often_it_is_pressed() {
    let mut rt = runtime(scene("settings-general"));
    press(&mut rt, keys::REFRESH);
    press(&mut rt, keys::REFRESH);
    assert!(rt.state.shell.take_settings_refresh());
    assert!(!rt.state.shell.take_settings_refresh(), "taken once");
    // A press that was never made records nothing.
    assert!(!runtime(scene("settings-general"))
        .state
        .shell
        .take_settings_refresh());
}

#[test]
fn a_helper_press_picks_it_and_the_detail_follows() {
    let mut rt = runtime(scene("settings-helpers"));
    let first = Tree::of(&rt).name_of(keys::DETAIL_NAME).expect("detail");
    press(&mut rt, &keys::helper(1));
    assert_eq!(rt.state.shell.settings.page.picked_helper(), Some(1));
    let second = Tree::of(&rt).name_of(keys::DETAIL_NAME).expect("detail");
    assert_ne!(first, second);
    assert_eq!(second, "researcher");
}

#[test]
fn nothing_on_the_pages_edits_a_setting() {
    // The only controls are buttons and tabs: no field, switch, check box,
    // radio, slider or menu, so there is nothing to save and nothing that
    // could weaken a safety rule.
    let editable = [
        Role::TextInput,
        Role::MultilineTextInput,
        Role::CheckBox,
        Role::Switch,
        Role::RadioButton,
        Role::Slider,
        Role::ComboBox,
        Role::SpinButton,
        Role::ListBox,
        Role::MenuItem,
    ];
    for s in settings_scenes() {
        let rt = runtime(s.model);
        let tree = Tree::of(&rt);
        for n in page_nodes(&tree) {
            assert!(
                !editable.contains(&n.role()),
                "{}: an editable control {:?}",
                s.name,
                n.role()
            );
        }
        // And the model has no press that writes: every press is a group, a
        // helper, Read again or the gear.
        let pressable: Vec<_> = page_nodes(&tree)
            .into_iter()
            .filter(|n| n.role() == Role::Button || n.role() == Role::Tab)
            .filter_map(|n| n.author_id().map(str::to_owned))
            .filter(|k| k.starts_with("settings-"))
            .collect();
        for k in pressable {
            assert!(
                k == keys::REFRESH
                    || k.starts_with("settings-group-")
                    || k.starts_with("settings-helper-"),
                "{}: {k}",
                s.name
            );
        }
    }
}

#[test]
fn the_safety_page_states_the_always_ask_list_and_has_no_toggle_for_it() {
    let rt = runtime(scene("settings-safety"));
    let words = Tree::of(&rt).words();
    assert!(words.iter().any(|w| w == strings::settings::ALWAYS_ASKS));
    for item in strings::settings::ALWAYS_ASKS_ITEMS {
        assert!(words.iter().any(|w| w == item), "{item}");
    }
    assert!(words
        .iter()
        .any(|w| w == strings::settings::ALWAYS_ASKS_NOTE));
}

#[test]
fn a_task_open_stays_open_while_the_settings_hold_the_area() {
    let mut m = scenes::all()
        .into_iter()
        .map(|s| s.model)
        .find(|m| m.task.shown().is_some())
        .expect("a scene with a task on screen");
    let open: Vec<String> = m.task.open().iter().map(|t| format!("{t:?}")).collect();
    assert!(!open.is_empty());
    m.toggle_settings();
    assert!(m.task.shown().is_none(), "the Settings took the area");
    let mut rt = runtime(m);
    assert!(Tree::of(&rt).key(keys::PAGE).is_some());
    press(&mut rt, &settings_tile());
    assert!(!rt.state.shell.settings_open());
    let after: Vec<String> = rt
        .state
        .shell
        .task
        .open()
        .iter()
        .map(|t| format!("{t:?}"))
        .collect();
    assert_eq!(after, open, "no task was closed by the Settings");
}
