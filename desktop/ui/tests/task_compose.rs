//! The composer and the tabs: Enter sends, Shift+Enter breaks the line, an
//! Enter that belongs to an input method does not send, a note written while a
//! turn runs is a note, words come back when a send was refused, the box grows
//! to a limit, and up to three tasks are open at once, closing one letting go of
//! the words typed in it.

mod common;
mod task_support;

use common::{focus, press, Tree};
use task_support::*;
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::{TaskCall, COMPOSER_LINES, MAX_OPEN_TASKS};
use tole_rune_ui::task::fixtures::{finished, waiting, working, Script};
use tole_rune_ui::task::keys;

fn sends(rt: &mut rune::Runtime<common::App>) -> Vec<TaskCall> {
    rt.state
        .shell
        .task
        .take_calls()
        .into_iter()
        .map(|(_, call)| call)
        .filter(|c| matches!(c, TaskCall::Send(_) | TaskCall::Steer(_)))
        .collect()
}

fn composer_text(rt: &rune::Runtime<common::App>) -> String {
    page(rt).composer_text(ID).unwrap_or_default().to_owned()
}

fn ready(sim: &tole_rune_ui::task::TaskSim) -> rune::Runtime<common::App> {
    let mut rt = open(host_shell(&[(ID, sim)]));
    focus(&mut rt, &keys::composer_input(ID));
    rt.state.shell.task.take_calls();
    rt
}

#[test]
fn enter_sends_what_was_typed_and_empties_the_box() {
    let sim = finished().sim(false);
    let mut rt = ready(&sim);
    type_text(&mut rt, "Thank you");
    assert_eq!(composer_text(&rt), "Thank you");
    enter(&mut rt, false);
    assert_eq!(sends(&mut rt), vec![TaskCall::Send("Thank you".to_owned())]);
    assert_eq!(composer_text(&rt), "");
}

#[test]
fn enter_with_nothing_typed_sends_nothing() {
    let sim = finished().sim(false);
    let mut rt = ready(&sim);
    enter(&mut rt, false);
    type_text(&mut rt, "   ");
    enter(&mut rt, false);
    assert!(sends(&mut rt).is_empty());
}

#[test]
fn shift_enter_breaks_the_line_and_sends_nothing() {
    let sim = finished().sim(false);
    let mut rt = ready(&sim);
    type_text(&mut rt, "first");
    enter(&mut rt, true);
    type_text(&mut rt, "second");
    assert_eq!(composer_text(&rt), "first\nsecond");
    assert!(sends(&mut rt).is_empty());
    enter(&mut rt, false);
    assert_eq!(
        sends(&mut rt),
        vec![TaskCall::Send("first\nsecond".to_owned())]
    );
}

#[test]
fn an_enter_that_belongs_to_an_input_method_does_not_send() {
    let sim = finished().sim(false);
    let mut rt = ready(&sim);
    type_text(&mut rt, "nihao");
    preedit(&mut rt, "ni");
    enter(&mut rt, false);
    assert!(sends(&mut rt).is_empty(), "the input method took the Enter");
}

#[test]
fn a_note_while_a_turn_runs_is_a_note_and_shows_as_the_owners_words() {
    let mut rt = open(shell_one(working().sim(false)));
    focus(&mut rt, &keys::composer_input(ID));
    type_text(&mut rt, "Use the formal tone");
    enter(&mut rt, false);
    let view = view(&rt, ID);
    assert_eq!(view.owner_rows, 2, "the note is a row of the owner's words");
    let shown = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("task-words-"))
        })
        .filter_map(|e| e.text)
        .any(|t| t == "Use the formal tone");
    assert!(shown, "the owner's words stand as they were typed");
    assert_eq!(composer_text(&rt), "");
}

#[test]
fn a_note_is_a_steer_call_and_a_prompt_a_send_call() {
    let busy = working().sim(false);
    let mut rt = ready(&busy);
    type_text(&mut rt, "now this");
    enter(&mut rt, false);
    assert_eq!(sends(&mut rt), vec![TaskCall::Steer("now this".to_owned())]);

    let idle = finished().sim(false);
    let mut rt = ready(&idle);
    type_text(&mut rt, "and then this");
    enter(&mut rt, false);
    assert_eq!(
        sends(&mut rt),
        vec![TaskCall::Send("and then this".to_owned())]
    );
}

#[test]
fn a_task_waiting_for_an_ok_takes_no_prompt() {
    let sim = waiting().sim(false);
    let mut rt = ready(&sim);
    type_text(&mut rt, "hurry up");
    enter(&mut rt, false);
    assert!(sends(&mut rt).is_empty());
    assert_eq!(composer_text(&rt), "hurry up", "the words stay");
    let tree = Tree::of(&rt);
    assert!(
        tree.key(&keys::send(ID)).is_some_and(|n| n.is_disabled()),
        "the send button is not pressable"
    );
}

#[test]
fn a_refusal_by_the_task_brings_the_words_back() {
    let mut rt = open(shell_one(finished().sim(false)));
    rt.state
        .shell
        .task
        .sim_mut(ID)
        .expect("a simulated task")
        .refusing(true);
    focus(&mut rt, &keys::composer_input(ID));
    type_text(&mut rt, "please do not lose me");
    enter(&mut rt, false);
    for _ in 0..3 {
        common::settle(&mut rt);
    }
    // A simulation answers inside the press, so the box is already refilled:
    // that the Enter sent anything is what the task's refusal counter says.
    let seen = view(&rt, ID);
    assert_eq!(
        seen.ignored, 1,
        "the task was sent the words and refused them"
    );
    assert_eq!(seen.owner_rows, 1, "a refused prompt adds no row");
    assert_eq!(composer_text(&rt), "please do not lose me");
}

#[test]
fn a_driver_that_refuses_gets_an_empty_box_first_and_the_words_come_back_after() {
    let mut sim = finished().sim(false);
    let mut rt = ready(&sim);
    type_text(&mut rt, "please do not lose me");
    enter(&mut rt, false);
    assert_eq!(composer_text(&rt), "", "sent: the box waits empty");
    let calls = sends(&mut rt);
    let words_sent = TaskCall::Send("please do not lose me".to_owned());
    assert_eq!(calls, vec![words_sent.clone()]);
    sim.refusing(true);
    assert!(!sim.apply(&words_sent), "the driver refused it");
    rt.state.shell.task.set_view(ID, sim.view());
    rt.invalidate();
    common::settle(&mut rt);
    assert_eq!(view(&rt, ID).ignored, 1);
    assert_eq!(composer_text(&rt), "please do not lose me");
}

#[test]
fn a_send_refused_as_it_was_made_says_so_and_keeps_the_words() {
    let sim = finished().sim(false);
    let mut rt = ready(&sim);
    type_text(&mut rt, "are you there");
    enter(&mut rt, false);
    assert_eq!(composer_text(&rt), "");
    let call = TaskCall::Send("are you there".to_owned());
    rt.state.shell.task.call_refused(ID, &call);
    rt.invalidate();
    common::settle(&mut rt);
    assert_eq!(composer_text(&rt), "are you there");
    assert_eq!(
        Tree::of(&rt).name_of(keys::COMPOSER_NOTE).as_deref(),
        Some(words::SEND_REFUSED),
        "the note says the words are still here"
    );
}

#[test]
fn a_refused_viewport_after_a_send_that_is_not_settled_leaves_the_box_empty() {
    let sim = finished().sim(false);
    let mut rt = ready(&sim);
    type_text(&mut rt, "send me once");
    enter(&mut rt, false);
    assert_eq!(composer_text(&rt), "");
    let viewport = TaskCall::Viewport {
        top: 0.0,
        height: 300.0,
        overscan: 0.0,
    };
    for other in [viewport, TaskCall::Heights(vec![(0, 40.0)]), TaskCall::Stop] {
        rt.state.shell.task.call_refused(ID, &other);
        rt.invalidate();
        common::settle(&mut rt);
        assert_eq!(composer_text(&rt), "", "{other:?} is not the message");
        assert!(Tree::of(&rt).key(keys::COMPOSER_NOTE).is_none());
    }
    // The send itself, refused, gives the words back (once).
    let call = TaskCall::Send("send me once".to_owned());
    rt.state.shell.task.call_refused(ID, &call);
    rt.invalidate();
    common::settle(&mut rt);
    assert_eq!(composer_text(&rt), "send me once");
    rt.state.shell.task.call_refused(ID, &call);
    assert_eq!(composer_text(&rt), "send me once", "not given back twice");
}

#[test]
fn the_box_grows_with_its_lines_and_stops_at_its_limit() {
    let sim = finished().sim(false);
    let mut rt = ready(&sim);
    let one = rect(&rt, &keys::composer(ID))[3];
    for _ in 0..4 {
        type_text(&mut rt, "line");
        enter(&mut rt, true);
    }
    let four = rect(&rt, &keys::composer(ID))[3];
    assert!(four > one, "grown from {one} to {four}");
    for _ in 0..(COMPOSER_LINES.1 + 6) {
        type_text(&mut rt, "line");
        enter(&mut rt, true);
    }
    let most = rect(&rt, &keys::composer(ID))[3];
    for _ in 0..6 {
        type_text(&mut rt, "line");
        enter(&mut rt, true);
    }
    let still = rect(&rt, &keys::composer(ID))[3];
    assert!(most > four);
    assert!((still - most).abs() < 0.5, "capped: {most} then {still}");
}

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
        (
            "t-3",
            Script::new().said("Third task here").busy(false).sim(false),
        ),
    ]
}

#[test]
fn up_to_three_tasks_are_open_and_a_fourth_says_there_is_no_room() {
    assert_eq!(MAX_OPEN_TASKS, 3);
    let mut rt = open(shell_of(three()));
    let tree = Tree::of(&rt);
    for at in 0..3 {
        assert!(tree.key(&keys::tab(at)).is_some(), "tab {at}");
    }
    assert!(tree.key(&keys::tab(3)).is_none());
    assert!(tree.key(keys::FULL).is_none());
    press(&mut rt, keys::NEW_TAB);
    assert_eq!(
        Tree::of(&rt).name_of(keys::FULL).as_deref(),
        Some(words::too_many_tasks(MAX_OPEN_TASKS).as_str())
    );
    assert_eq!(page(&rt).shown(), Some("t-1"), "nothing was opened");
}

#[test]
fn a_tab_shows_its_task_and_the_composer_of_each_keeps_its_own_words() {
    let mut rt = open(shell_of(three()));
    focus(&mut rt, &keys::composer_input("t-1"));
    type_text(&mut rt, "for the first");
    press(&mut rt, &keys::tab(1));
    assert_eq!(page(&rt).shown(), Some("t-2"));
    assert!(element(&rt, &keys::composer_input("t-1")).is_none());
    type_text(&mut rt, "for the second");
    assert_eq!(page(&rt).composer_text("t-2"), Some("for the second"));
    press(&mut rt, &keys::tab(0));
    assert_eq!(page(&rt).composer_text("t-1"), Some("for the first"));
}

#[test]
fn closing_a_tab_drops_its_unsent_words_and_shows_the_neighbour() {
    let mut rt = open(shell_of(three()));
    press(&mut rt, &keys::tab(1));
    focus(&mut rt, &keys::composer_input("t-2"));
    type_text(&mut rt, "never sent");
    press(&mut rt, &keys::close_tab(1));
    assert_eq!(rt.state.shell.task.take_closed(), vec!["t-2".to_owned()]);
    assert_eq!(
        page(&rt).composer_text("t-2"),
        None,
        "the words went with it"
    );
    assert_eq!(page(&rt).open().len(), 2);
    assert!(
        matches!(page(&rt).shown(), Some("t-1" | "t-3")),
        "a neighbour takes the place: {:?}",
        page(&rt).shown()
    );
    assert!(Tree::of(&rt).key(&keys::tab(2)).is_none());
}
