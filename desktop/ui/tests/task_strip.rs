//! The strip above the transcript and the steps under a "Working" group, as
//! the accessibility tree and the keyboard see them: the tab list has its own
//! name, each close button says which task it closes, closing a tab hands the
//! keyboard to the neighbour's composer, and the steps are a list.

mod common;
mod task_support;

use common::{focus, press, tab, Tree};
use rune::accesskit::Role;
use rune::{Key, KeyEvent, Mods};
use task_support::*;
use tole_desktop_model::strings::task as words;
use tole_rune_ui::task::fixtures::{finished, Script};
use tole_rune_ui::task::keys;

fn three() -> Vec<(&'static str, tole_rune_ui::task::TaskSim)> {
    vec![
        ("t-1", finished().sim(false)),
        (
            "t-2",
            Script::new()
                .said("Second task here")
                .busy(false)
                .sim(false),
        ),
        ("t-3", Script::new().busy(false).sim(false)),
    ]
}

#[test]
fn the_tab_list_has_its_own_name_and_the_add_button_keeps_its_own() {
    let rt = open(shell_of(three()));
    let tree = Tree::of(&rt);
    let list = tree.key(keys::STRIP).expect("the tab list");
    assert_eq!(list.role(), Role::TabList);
    assert_eq!(tree.name(list).as_deref(), Some(words::TABLIST));
    assert_ne!(words::TABLIST, words::ADD_TAB);
    assert_eq!(
        tree.name_of(keys::NEW_TAB).as_deref(),
        Some(words::ADD_TAB),
        "the button that adds a task is still named for what it does"
    );
}

#[test]
fn each_close_button_is_named_by_the_task_it_closes() {
    let rt = open(shell_of(three()));
    let tree = Tree::of(&rt);
    let names: Vec<String> = (0..3)
        .map(|at| tree.name_of(&keys::close_tab(at)).expect("a name"))
        .collect();
    for (at, name) in names.iter().enumerate() {
        let title = page(&rt)
            .tab_title(at)
            .unwrap_or_else(|| words::NEW_TASK_TAB.to_owned());
        assert_eq!(*name, words::close_tab(&title), "tab {at}");
        assert!(name.contains(&title));
    }
    assert!(names[0].contains("Sort the invoices"), "{names:?}");
    assert!(names[1].contains("Second task here"), "{names:?}");
    assert!(
        names[2].contains(words::NEW_TASK_TAB),
        "a task with no words yet is the new task: {names:?}"
    );
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 3, "no two close buttons alike: {names:?}");
}

fn space(rt: &mut rune::Runtime<common::App>) {
    rt.key(KeyEvent {
        key: Key::Text(" ".to_owned()),
        mods: Mods::default(),
    });
    common::settle(rt);
}

/// Tab (a real press) until the element keyed `key` has the focus.
fn tab_to(rt: &mut rune::Runtime<common::App>, key: &str) {
    for _ in 0..60 {
        if Tree::of(rt).focused_key().as_deref() == Some(key) {
            return;
        }
        tab(rt, false);
    }
    panic!("Tab never reached {key}");
}

#[test]
fn closing_the_shown_tab_with_the_keyboard_puts_the_caret_in_the_neighbours_box() {
    let mut rt = open(shell_of(three()));
    press(&mut rt, &keys::tab(1));
    assert_eq!(page(&rt).shown(), Some("t-2"));
    tab_to(&mut rt, &keys::close_tab(1));
    space(&mut rt);
    assert_eq!(rt.state.shell.task.take_closed(), vec!["t-2".to_owned()]);
    let shown = page(&rt).shown().expect("a neighbour is shown").to_owned();
    assert!(matches!(shown.as_str(), "t-1" | "t-3"), "{shown}");
    assert_eq!(
        Tree::of(&rt).focused_key(),
        Some(keys::composer_input(&shown)),
        "the keyboard did not fall to nothing"
    );
}

#[test]
fn closing_a_tab_with_a_click_hands_the_keyboard_on_too() {
    let mut rt = open(shell_of(three()));
    focus(&mut rt, &keys::close_tab(0));
    press(&mut rt, &keys::close_tab(0));
    let shown = page(&rt).shown().expect("a neighbour is shown").to_owned();
    assert_eq!(shown, "t-2");
    assert_eq!(
        Tree::of(&rt).focused_key(),
        Some(keys::composer_input("t-2"))
    );
    // Typing lands in that box.
    type_text(&mut rt, "straight away");
    assert_eq!(page(&rt).composer_text("t-2"), Some("straight away"));
}

#[test]
fn closing_the_last_tab_leaves_nothing_to_focus_and_does_not_panic() {
    let mut rt = open(shell_one(finished().sim(false)));
    press(&mut rt, &keys::close_tab(0));
    assert_eq!(page(&rt).shown(), None);
    assert!(page(&rt).open().is_empty());
    assert!(element(&rt, &keys::composer_input(ID)).is_none());
}

#[test]
fn the_steps_of_a_group_are_a_list_of_items() {
    let mut rt = open(shell_one(finished().sim(false)));
    assert!(element(&rt, &keys::steps(1)).is_none(), "folded at first");
    press(&mut rt, &keys::group(1));
    let tree = Tree::of(&rt);
    let list = tree.key(&keys::steps(1)).expect("the list of steps");
    assert_eq!(list.role(), Role::List);
    let items: Vec<_> = list.children().to_vec();
    assert_eq!(items.len(), 3, "one item for each of the three steps");
    for at in 0..3 {
        let node = tree.key(&keys::step(1, at)).expect("a step");
        assert_eq!(node.role(), Role::ListItem, "step {at}");
    }
    // Every list item sits under the list, none loose.
    assert_eq!(tree.with_role(Role::ListItem).len(), 3);
}
