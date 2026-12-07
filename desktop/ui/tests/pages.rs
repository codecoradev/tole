//! The home page (board S2) through the accessibility tree: the folders to
//! start in, "Start", and what the app is asked to do when it is pressed. The
//! composer and the starter cards have their own tests (`home_compose.rs`).

mod common;

use common::{press, runtime, tab, Tree};
use rune::accesskit::Toggled;
use tole_desktop_model::strings::home as words;
use tole_desktop_model::{strings, Action, ConnectionStatus, HomeStop, ShellState};
use tole_rune_ui::fixtures::sampled;
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::home::Start;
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
    assert_eq!(tree.name(start).as_deref(), Some(words::START));
    press(&mut rt, keys::HOME_START);
    assert_eq!(
        rt.state.shell.take_start(),
        Some(Start {
            folder: Some(id),
            words: None
        })
    );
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
        .any(|s| matches!(s, Stop::Home(HomeStop::Start))));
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
fn a_try_that_did_nothing_is_told_under_the_button_in_the_models_words() {
    use tole_desktop_model::strings::{start_problem_text, StartProblem};

    for problem in [
        StartProblem::TooMany { max: 3 },
        StartProblem::NotReady,
        StartProblem::Busy,
        StartProblem::ServeFailed,
        StartProblem::Other,
    ] {
        let mut m = connected();
        m.start_problem = Some(problem);
        let rt = runtime(m);
        let tree = Tree::of(&rt);
        let words = start_problem_text(problem);
        assert_eq!(
            tree.name_of(keys::HOME_PROBLEM).as_deref(),
            Some(words.as_str())
        );
        assert!(tree.words().contains(&words));
    }
    // Nothing tried, nothing said; and a blocked home says why it is blocked,
    // not the problem of an earlier try.
    let rt = runtime(connected());
    assert!(Tree::of(&rt).key(keys::HOME_PROBLEM).is_none());
    let mut m = blocked();
    m.start_problem = Some(StartProblem::NotReady);
    let rt = runtime(m);
    assert!(Tree::of(&rt).key(keys::HOME_PROBLEM).is_none());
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
