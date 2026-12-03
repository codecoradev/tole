//! The home page (board S2) through the accessibility tree: the folders to
//! start in, "New task", and what the app is asked to do when it is pressed.

mod common;

use common::{press, runtime, tab, Tree};
use rune::accesskit::Toggled;
use tole_desktop_model::{strings, Action, ConnectionStatus, ShellState};
use tole_rune_ui::fixtures::sampled;
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::{keys, ShellModel};

fn blocked() -> ShellModel {
    sampled(ShellState::placeholder())
}

fn connected() -> ShellModel {
    let mut m = blocked();
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Connected));
    m
}

#[test]
fn pressing_a_folder_chip_selects_that_folder_and_the_chip_says_so() {
    let mut rt = runtime(connected());
    let folders = rt.state.shell.state.home().folders;
    assert!(folders.len() >= 2, "the sample has folders to choose from");
    let other = folders
        .iter()
        .find(|f| !f.selected)
        .expect("a folder that is not selected");
    let id = other.id;
    let key = keys::home_folder(id);
    let tree = Tree::of(&rt);
    assert_eq!(tree.name_of(&key).as_deref(), Some(other.name.as_str()));
    assert_ne!(tree.key(&key).unwrap().toggled(), Some(Toggled::True));

    press(&mut rt, &key);
    let m = &rt.state.shell;
    assert_eq!(m.state.selected_folder, Some(id));
    let home = m.state.home();
    assert!(home.folders.iter().all(|f| f.selected == (f.id == id)));
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(&key).unwrap().toggled(), Some(Toggled::True));
    for f in home.folders.iter().filter(|f| f.id != id) {
        assert_ne!(
            tree.key(&keys::home_folder(f.id)).unwrap().toggled(),
            Some(Toggled::True),
            "{}",
            f.name
        );
    }
}

#[test]
fn new_task_asks_the_app_to_start_in_the_selected_folder_once() {
    let mut rt = runtime(connected());
    assert!(rt.state.shell.state.home().can_start);
    let id = rt.state.shell.state.home().folders[1].id;
    press(&mut rt, &keys::home_folder(id));
    assert_eq!(rt.state.shell.take_start(), None, "choosing does not start");

    let tree = Tree::of(&rt);
    let start = tree.key(keys::HOME_START).expect("the start button");
    assert!(!start.is_disabled());
    assert_eq!(tree.name(start).as_deref(), Some(strings::HOME_START));
    press(&mut rt, keys::HOME_START);
    assert_eq!(rt.state.shell.take_start(), Some(Some(id)));
    assert_eq!(rt.state.shell.take_start(), None, "taken once");
}

#[test]
fn start_is_disabled_and_out_of_the_tab_order_while_the_model_says_it_cannot_start() {
    let mut rt = runtime(blocked());
    assert!(!rt.state.shell.state.home().can_start);
    let tree = Tree::of(&rt);
    let start = tree.key(keys::HOME_START).expect("drawn, though disabled");
    assert!(start.is_disabled());
    assert!(
        tree.words()
            .iter()
            .any(|w| w == strings::HOME_START_BLOCKED),
        "the model's reason is shown"
    );
    let order = focus::order(&rt.state.shell);
    assert!(!order
        .iter()
        .any(|s| matches!(s, Stop::Page(tole_desktop_model::FocusTarget::HomeStart))));
    // Tab never lands on it, and a click on it asks for nothing.
    let stops = order.len();
    for _ in 0..=stops {
        tab(&mut rt, false);
        assert_ne!(
            Tree::of(&rt).focused_key().as_deref(),
            Some(keys::HOME_START)
        );
    }
    rt.accessibility_action(keys::HOME_START, rune::accesskit::Action::Click, None);
    common::settle(&mut rt);
    assert_eq!(rt.state.shell.take_start(), None);
}

#[test]
fn start_is_enabled_and_has_no_blocked_note_while_the_model_says_it_can_start() {
    let rt = runtime(connected());
    let tree = Tree::of(&rt);
    assert!(!tree.key(keys::HOME_START).unwrap().is_disabled());
    assert!(!tree
        .words()
        .iter()
        .any(|w| w == strings::HOME_START_BLOCKED));
}
