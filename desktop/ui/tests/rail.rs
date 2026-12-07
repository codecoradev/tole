//! The rail through the accessibility tree: six tiles in the model's order,
//! named by its string table, with counts that are the model's (an unknown
//! count is the unknown mark, never a zero), the connection ring and the usage
//! gauge.

mod common;

use common::{press, runtime, Tree};
use rune::accesskit::{Role, Toggled};
use tole_desktop_model::task::PanelUsage;
use tole_desktop_model::{
    strings, Action, Badge, Connection, ConnectionStatus, Section, ShellState, Target,
};
use tole_rune_ui::{keys, ShellModel};

fn preview() -> ShellModel {
    ShellModel::new(ShellState::placeholder())
}

fn counts() -> ShellModel {
    let mut m = preview();
    m.dispatch(Action::SetApprovalsPending(Badge::Count(3)));
    m.dispatch(Action::SetAutomationsOn(Badge::Count(2)));
    m.dispatch(Action::SetDiscussionsNeedYou(Badge::Count(1)));
    m.dispatch(Action::SetSkillsNew(Badge::Count(4)));
    m
}

#[test]
fn the_rail_is_a_navigation_landmark_with_one_button_per_section_in_the_models_order() {
    let rt = runtime(preview());
    let tree = Tree::of(&rt);
    let rail = tree.key(keys::RAIL).expect("the rail");
    assert_eq!(rail.role(), Role::Navigation);
    assert_eq!(tree.name(rail).as_deref(), Some(strings::APP_NAME));
    let tiles: Vec<_> = Section::RAIL
        .iter()
        .map(|s| tree.key(&keys::section(*s)).expect("a tile"))
        .collect();
    assert_eq!(tiles.len(), Section::RAIL.len());
    for (tile, section) in tiles.iter().zip(Section::RAIL) {
        assert_eq!(tile.role(), Role::Button);
        assert_eq!(
            tree.name(tile).as_deref(),
            Some(strings::section_label(section))
        );
    }
    // The tiles are read in the rail's draw order: the six task sections,
    // then Settings at the bottom.
    let read: Vec<_> = tree
        .walk()
        .into_iter()
        .filter_map(|n| n.author_id())
        .filter(|k| k.starts_with("rail-section-"))
        .collect();
    let expected: Vec<_> = Section::RAIL.iter().map(|s| keys::section(*s)).collect();
    assert_eq!(read, expected);
}

#[test]
fn the_selected_section_is_pressed_and_a_press_selects_through_the_models_reducer() {
    let mut rt = runtime(preview());
    let on = |rt: &common::App| rt.shell.state.section;
    assert_eq!(on(&rt.state), Section::NewTask);
    let pressed = |t: &Tree, s: Section| t.key(&keys::section(s)).unwrap().toggled();
    let tree = Tree::of(&rt);
    assert_eq!(pressed(&tree, Section::NewTask), Some(Toggled::True));
    assert_eq!(pressed(&tree, Section::Approvals), Some(Toggled::False));
    press(&mut rt, &keys::section(Section::Approvals));
    assert_eq!(on(&rt.state), Section::Approvals);
    assert_eq!(rt.state.shell.prefs.last_section(), Section::Approvals);
    let tree = Tree::of(&rt);
    assert_eq!(pressed(&tree, Section::Approvals), Some(Toggled::True));
    assert_eq!(pressed(&tree, Section::NewTask), Some(Toggled::False));
}

#[test]
fn a_count_is_the_models_text_and_only_above_zero() {
    let rt = runtime(counts());
    let tree = Tree::of(&rt);
    let shell = &rt.state.shell;
    for section in Section::ALL {
        let tile = tree.key(&keys::section(section)).unwrap();
        assert_eq!(
            tile.description().map(str::to_owned),
            shell.state.badge_text(section),
            "{section:?}"
        );
    }
    assert_eq!(
        tree.key(&keys::section(Section::Approvals))
            .unwrap()
            .description(),
        Some("3")
    );
    // A quiet preview draws no count at all.
    let rt = runtime(preview());
    let tree = Tree::of(&rt);
    for section in Section::ALL {
        let tile = tree.key(&keys::section(section)).unwrap();
        assert_eq!(tile.description(), None, "{section:?}");
    }
}

#[test]
fn an_unknown_count_is_the_unknown_mark_and_never_a_zero() {
    let mut m = ShellModel::new(ShellState::new());
    m.dispatch(Action::SetApprovalsPending(Badge::Unknown));
    m.dispatch(Action::SetAutomationsOn(Badge::Count(0)));
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    for section in [
        Section::Approvals,
        Section::Automations,
        Section::SkillsAndTools,
    ] {
        let tile = tree.key(&keys::section(section)).unwrap();
        let expected = rt.state.shell.state.badge_text(section);
        assert_eq!(tile.description().map(str::to_owned), expected);
    }
    // Approvals and skills are unknown (the new shell's lists have not
    // answered): the mark. Automations is a known zero: nothing.
    for section in [Section::Approvals, Section::SkillsAndTools] {
        let tile = tree.key(&keys::section(section)).unwrap();
        assert_eq!(tile.description(), Some(strings::BADGE_UNKNOWN));
    }
    assert_eq!(
        tree.key(&keys::section(Section::Automations))
            .unwrap()
            .description(),
        None
    );
    assert!(
        !tree.words().iter().any(|w| w == "0"),
        "a zero is drawn: {:?}",
        tree.words()
    );
}

#[test]
fn the_ring_says_where_tole_is_connected_and_how_far_in_words() {
    for status in [
        ConnectionStatus::Preview,
        ConnectionStatus::Connecting,
        ConnectionStatus::Connected,
        ConnectionStatus::Unreachable,
    ] {
        let mut m = preview();
        m.dispatch(Action::SetConnectionStatus(status));
        let rt = runtime(m);
        let tree = Tree::of(&rt);
        let ring = tree.key(keys::RING).expect("the ring");
        assert_eq!(ring.role(), Role::Status);
        let indicator = rt.state.shell.state.connection_indicator();
        assert_eq!(
            tree.name(ring),
            Some(format!("{}, {}", indicator.target, indicator.status))
        );
    }
}

#[test]
fn a_remote_server_never_reads_as_connected_in_the_ring() {
    let mut m = preview();
    m.dispatch(Action::SetConnection(Connection {
        target: Target::Remote {
            name: "Office server".to_owned(),
        },
        status: ConnectionStatus::Connected,
    }));
    let rt = runtime(m);
    let name = Tree::of(&rt).name_of(keys::RING).unwrap();
    assert!(name.contains("Office server"), "{name}");
    assert!(!name.contains(strings::status_label(ConnectionStatus::Connected)));
}

#[test]
fn the_usage_gauge_is_drawn_only_when_the_model_has_a_usage() {
    let rt = runtime(preview());
    assert!(Tree::of(&rt).key(keys::GAUGE).is_none());

    // A usage whose share is unknown is not a gauge at zero: no gauge.
    let mut m = preview();
    m.usage = Some(PanelUsage::default());
    assert!(Tree::of(&runtime(m)).key(keys::GAUGE).is_none());

    let usage = PanelUsage {
        context_permille: Some(480),
        ..PanelUsage::default()
    };
    let mut m = preview();
    m.usage = Some(usage);
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    let gauge = tree.key(keys::GAUGE).expect("the gauge");
    assert_eq!(gauge.role(), Role::ProgressIndicator);
    assert_eq!(tree.name(gauge), usage.context_text());
    assert_eq!(gauge.numeric_value(), Some(48.0));

    // A hostile figure is a full bar with a label that says full, not 6553%.
    let mut m = preview();
    m.usage = Some(PanelUsage {
        context_permille: Some(u16::MAX),
        ..PanelUsage::default()
    });
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    let gauge = tree.key(keys::GAUGE).expect("the gauge");
    assert_eq!(tree.name(gauge).as_deref(), Some("Context 100%"));
    assert_eq!(gauge.numeric_value(), Some(100.0));
}

#[test]
fn every_interactive_element_of_the_rail_has_a_name_and_decoration_has_none() {
    let rt = runtime(counts());
    let tree = Tree::of(&rt);
    for node in tree.walk() {
        // Rune's own live-region announcer is a keyless Status node; it is not
        // drawn by the shell.
        if node.author_id().is_none() {
            continue;
        }
        if matches!(node.role(), Role::Button | Role::Navigation | Role::Status) {
            assert!(
                tree.name(node).is_some(),
                "{:?} {:?} has no name: {node:?}",
                node.role(),
                node.author_id()
            );
        }
    }
    // The marks and the count pills are hidden: no stray unnamed images.
    assert!(tree.with_role(Role::Image).is_empty());
}
