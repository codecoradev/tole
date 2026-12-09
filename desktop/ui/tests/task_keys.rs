//! Keyboard on a task: Tab visits the controls of the page in the model's order
//! (the tabs, the status row's buttons, the folds, Jump to latest, the composer
//! and Send), and Stop is reachable and works from the keyboard.

mod common;
mod task_support;

use common::{focus, tab, Tree};
use rune::{Key, KeyEvent, Mods};
use task_support::*;
use tole_desktop_model::task::{TaskCall, TaskStop};
use tole_rune_ui::focus;
use tole_rune_ui::task::fixtures::{finished, long, waiting, working};
use tole_rune_ui::task::keys;

/// The keys Tab should visit, in order, and the ones it did.
fn walk(rt: &mut rune::Runtime<common::App>) -> (Vec<String>, Vec<String>) {
    let shell = &rt.state.shell;
    let want: Vec<String> = focus::order(shell)
        .iter()
        .filter_map(|s| focus::key(s, shell))
        .collect();
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(rt, false);
        seen.push(Tree::of(rt).focused_key().unwrap_or_default());
    }
    (want, seen)
}

fn stops(rt: &rune::Runtime<common::App>) -> Vec<TaskStop> {
    page(rt).stops(None, false)
}

#[test]
fn tab_walks_a_running_task_in_the_models_order_with_stop_among_them() {
    let mut rt = open(shell_one(working().sim(false)));
    assert!(stops(&rt).contains(&TaskStop::Stop));
    let (want, seen) = walk(&mut rt);
    assert_eq!(seen, want);
    assert!(want.contains(&keys::STOP.to_owned()));
}

#[test]
fn a_task_waiting_for_an_ok_has_the_way_to_approvals_in_the_order() {
    let mut rt = open(shell_one(waiting().sim(false)));
    assert!(stops(&rt).contains(&TaskStop::OpenApprovals));
    let (want, seen) = walk(&mut rt);
    assert_eq!(seen, want);
    assert!(want.contains(&keys::OPEN_APPROVALS.to_owned()));
}

#[test]
fn an_open_group_adds_its_fold_and_its_technical_link() {
    let mut rt = open(shell_one(finished().sim(false)));
    assert!(stops(&rt).contains(&TaskStop::Group(1)));
    assert!(!stops(&rt).contains(&TaskStop::Technical(1)));
    common::press(&mut rt, &keys::group(1));
    assert!(stops(&rt).contains(&TaskStop::Technical(1)));
    // The open group and the Done card fill the list, so reaching a control in
    // it scrolls it and "Jump to latest" appears part-way through the walk:
    // that button has its own test below. Apart from it, Tab visits the model's
    // whole order, stop for stop.
    common::settle(&mut rt);
    let shell = &rt.state.shell;
    let want: Vec<String> = focus::order(shell)
        .iter()
        .filter_map(|s| focus::key(s, shell))
        .filter(|k| k != keys::JUMP)
        .collect();
    assert!(want.contains(&keys::technical(1)));
    assert!(want.contains(&keys::DONE_DETAILS.to_owned()));
    let mut seen = Vec::new();
    for _ in 0..want.len() + 2 {
        tab(&mut rt, false);
        let at = Tree::of(&rt).focused_key().unwrap_or_default();
        if at != keys::JUMP {
            seen.push(at);
        }
        if seen.len() == want.len() {
            break;
        }
    }
    assert_eq!(seen, want);
}

#[test]
fn jump_to_latest_is_a_stop_only_while_it_is_there_and_send_only_with_words() {
    let mut rt = open(shell_one(long(30).busy(true).sim(false)));
    assert!(!stops(&rt).contains(&TaskStop::Jump));
    assert!(!stops(&rt).contains(&TaskStop::Send));
    rt.wheel(800.0, 350.0, 600.0);
    common::settle(&mut rt);
    assert!(stops(&rt).contains(&TaskStop::Jump));
    focus(&mut rt, &keys::composer_input(ID));
    type_text(&mut rt, "a word");
    assert!(stops(&rt).contains(&TaskStop::Send));
    let (mut want, seen) = walk(&mut rt);
    // The composer had the focus: Tab goes on from there and comes round.
    let from = want.iter().position(|k| *k == seen[0]).expect("a stop");
    want.rotate_left(from);
    assert_eq!(seen, want);
}

#[test]
fn stop_works_from_the_keyboard_with_space() {
    let sim = working().sim(false);
    let mut rt = open(host_shell(&[(ID, &sim)]));
    rt.state.shell.task.take_calls();
    focus(&mut rt, keys::STOP);
    rt.key(KeyEvent {
        key: Key::Text(" ".to_owned()),
        mods: Mods::default(),
    });
    common::settle(&mut rt);
    let calls = rt.state.shell.task.take_calls();
    let stops = calls
        .iter()
        .filter(|(id, c)| id == ID && *c == TaskCall::Stop)
        .count();
    assert_eq!(stops, 1, "one press, one Stop call: {calls:?}");
}
