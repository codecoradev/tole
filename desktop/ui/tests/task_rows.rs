//! What a task shows: the owner's words in a bubble, Tole's answer as Markdown
//! that never opens a link, the folding "Working" group with its technical
//! details, a failed step in the danger colour and in words, the status row and
//! the marks.

mod common;
mod task_support;

use common::{press, Tree};
use rune::accesskit::Role;
use task_support::*;
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::{ink, step_look, Mark, StepState, TaskCall};
use tole_desktop_model::Section;
use tole_rune_ui::task::fixtures::{failed, finished, hostile, noted, waiting, working, writing};
use tole_rune_ui::task::keys;
use tole_rune_ui::tokens;

fn texts(rt: &rune::Runtime<common::App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn has_text(rt: &rune::Runtime<common::App>, part: &str) -> bool {
    texts(rt).iter().any(|t| t.contains(part))
}

#[test]
fn the_owners_prompt_is_a_bubble_on_the_right_and_the_answer_is_markdown() {
    let rt = open(shell_one(finished().sim(false)));
    let prompt = element(&rt, &keys::words(0)).expect("the owner's words");
    assert!(prompt
        .text
        .as_deref()
        .is_some_and(|t| t.starts_with("Sort the invoices")));
    let list = rect(&rt, &keys::content(ID));
    let right = prompt.rect[0] + prompt.rect[2];
    assert!(
        right > list[0] + list[2] * 0.6,
        "the owner's bubble stands to the right: ends at {right} of {list:?}"
    );
    // The answer is drawn from Markdown: no marks of it are left in the words.
    assert!(has_text(&rt, "12 invoices"));
    assert!(has_text(&rt, "Nothing was deleted"));
    assert!(!texts(&rt)
        .iter()
        .any(|t| t.contains("**") || t.contains("## ")));
    assert!(has_text(&rt, "suppliers/acme/0001.pdf"), "the code block");
}

#[test]
fn the_group_folds_and_opens_and_its_technical_details_open_and_close() {
    let mut rt = open(shell_one(finished().sim(false)));
    let header = words::group_header(3, false);
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(&keys::group(1)).as_deref(),
        Some(header.as_str())
    );
    assert!(element(&rt, &keys::step(1, 0)).is_none(), "folded at first");

    press(&mut rt, &keys::group(1));
    let step = Tree::of(&rt).name_of(&keys::step(1, 0)).expect("a step");
    assert!(step.ends_with(words::step_state(StepState::Done)), "{step}");
    assert!(element(&rt, &keys::step_tech(1, 0)).is_none());

    press(&mut rt, &keys::technical(1));
    let tech = element(&rt, &keys::step_tech(1, 0)).expect("technical details");
    assert!(tech
        .text
        .as_deref()
        .is_some_and(|t| t.contains("read_file")));
    assert_eq!(
        Tree::of(&rt).name_of(&keys::technical(1)).as_deref(),
        Some(words::TECH_HIDE)
    );
    press(&mut rt, &keys::technical(1));
    assert!(element(&rt, &keys::step_tech(1, 0)).is_none());

    press(&mut rt, &keys::group(1));
    assert!(element(&rt, &keys::step(1, 0)).is_none(), "folded again");
}

#[test]
fn a_failed_step_is_the_danger_colour_and_says_so_in_words() {
    let mut rt = open(shell_one(failed().sim(false)));
    press(&mut rt, &keys::group(1));
    let p = tokens::palette();
    let danger = tokens::color(ink(&p, step_look(StepState::Failed).state));
    let fine = tokens::color(ink(&p, step_look(StepState::Done).state));
    assert_ne!(danger, fine);
    let bad = element(&rt, &keys::step_state(1, 1)).expect("the failed step");
    assert_eq!(
        bad.text.as_deref(),
        Some(words::step_state(StepState::Failed))
    );
    assert_eq!(bad.text_color, Some(danger));
    let dot = element(&rt, &keys::step_dot(1, 1)).expect("its dot");
    assert_eq!(
        dot.fill,
        tokens::color(ink(&p, step_look(StepState::Failed).dot))
    );
    let good = element(&rt, &keys::step_state(1, 0)).expect("the step before");
    assert_eq!(
        good.text.as_deref(),
        Some(words::step_state(StepState::Done))
    );
    assert_eq!(good.text_color, Some(fine));
    // The label a reader hears carries the state too, not only the colour.
    let heard = Tree::of(&rt).name_of(&keys::step(1, 1)).expect("a name");
    assert!(
        heard.ends_with(words::step_state(StepState::Failed)),
        "{heard}"
    );
}

#[test]
fn an_answer_never_opens_a_link_or_fetches_an_image() {
    let rt = open(shell_one(hostile().sim(false)));
    let tree = Tree::of(&rt);
    assert!(tree.with_role(Role::Link).is_empty(), "no link element");
    assert!(tree.with_role(Role::Image).is_empty(), "no image element");
    // The words stay, as text.
    assert!(has_text(&rt, "the invoice"));
    assert!(has_text(&rt, "https://evil.invalid/auto"));
    // And nothing in the tree can be pressed except the page's own controls.
    for button in tree.with_role(Role::Button) {
        let name = tree.name(button).unwrap_or_default();
        // (The owner's own first words, "evil txt.exe", name a close button.)
        assert!(!name.contains("evil.invalid"), "a control named {name}");
    }
}

#[test]
fn the_status_row_says_what_is_going_on_and_stop_is_there_while_it_is() {
    let rt = open(shell_one(working().sim(false)));
    let view = view(&rt, ID);
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::STATUS).as_deref(),
        Some(words::status_text(&view.status).as_str())
    );
    assert!(
        tree.key(keys::STOP).is_some(),
        "a running turn can be stopped"
    );
    assert_eq!(
        tree.name_of(keys::CHIP).as_deref(),
        Some(words::look_only_chip(false))
    );

    let done = open(shell_one(finished().sim(false)));
    assert!(Tree::of(&done).key(keys::STOP).is_none(), "nothing to stop");

    let look = open(shell_one(finished().sim(true)));
    assert_eq!(
        Tree::of(&look).name_of(keys::CHIP).as_deref(),
        Some(words::look_only_chip(true))
    );
}

#[test]
fn stop_is_pressed_once_and_recorded_as_a_call() {
    let sim = working().sim(false);
    let mut rt = open(host_shell(&[(ID, &sim)]));
    rt.state.shell.task.take_calls();
    press(&mut rt, keys::STOP);
    let calls = rt.state.shell.task.take_calls();
    let stops = calls
        .iter()
        .filter(|(id, c)| id == ID && *c == TaskCall::Stop)
        .count();
    assert_eq!(stops, 1, "one press, one Stop call: {calls:?}");
}

#[test]
fn a_task_waiting_for_an_ok_offers_the_way_to_approvals() {
    let mut rt = open(shell_one(waiting().sim(false)));
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::OPEN_APPROVALS).as_deref(),
        Some(words::OPEN_APPROVALS)
    );
    press(&mut rt, keys::OPEN_APPROVALS);
    assert_eq!(
        rt.state.shell.state.section,
        Section::Approvals,
        "the press goes to the Approvals section"
    );
}

#[test]
fn a_turn_that_is_writing_is_marked_and_a_note_shows_as_the_owners_words() {
    let rt = open(shell_one(writing().sim(false)));
    let mark = Tree::of(&rt).name_of(keys::MARK).expect("a mark");
    assert_eq!(mark, words::mark_label(Mark::Writing));
    assert!(
        has_text(&rt, "I found the repair clause"),
        "the draft shows"
    );

    let rt = open(shell_one(noted().sim(false)));
    let note = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("task-words-"))
        })
        .filter_map(|e| e.text)
        .find(|t| t.contains("formal tone"))
        .expect("the note");
    assert_eq!(note, "Use the formal tone, please.", "no wrapper around it");
}
