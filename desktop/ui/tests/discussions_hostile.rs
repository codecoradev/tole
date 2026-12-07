//! Text from outside on the Discussions page: a question, the helpers' roles,
//! a digest line, the outcome, the server's refusal and the words of a cost
//! check. The model cleans every string before it reaches a view
//! (`printable`); this drives the hostile scene through the window and reads
//! the whole tree, and checks that a press still names the exact discussion it
//! was made on.

mod common;

use common::{press, runtime, Tree};
use tole_desktop_model::discussions::{
    CallResult, DiscussionsCall, EstimateSlot, Pane, RawEstimate, StartSlot,
};
use tole_rune_ui::discussions::{fixtures, keys, scenes};

/// A character that hides, reorders or controls text: the model's predicate.
fn unsafe_char(c: char) -> bool {
    tole_desktop_model::is_hidden_char(c)
}

fn all_words(rt: &rune::Runtime<common::App>) -> Vec<String> {
    let tree = Tree::of(rt);
    let mut out = tree.words();
    for node in tree.walk() {
        out.extend(node.label().map(str::to_owned));
        out.extend(node.description().map(str::to_owned));
    }
    out
}

fn assert_clean(rt: &rune::Runtime<common::App>, what: &str) {
    let words = all_words(rt);
    assert!(
        words.len() > 20,
        "{what}: the page is drawn: {}",
        words.len()
    );
    for w in &words {
        assert!(
            !w.chars().any(unsafe_char),
            "{what}: an unsafe character in {w:?}"
        );
    }
}

fn hostile_report() -> rune::Runtime<common::App> {
    let (view, raw) = fixtures::hostile();
    runtime(scenes::reporting(view, raw))
}

#[test]
fn nothing_the_report_holds_has_a_control_or_a_bidirectional_character() {
    let rt = hostile_report();
    assert_clean(&rt, "report");
    let tree = Tree::of(&rt);
    // The text is drawn, cleaned: the hostile words are there, the marks not.
    assert!(tree.words().iter().any(|w| w.contains("Evilgnp.exe")));
}

#[test]
fn nothing_the_list_holds_has_a_control_or_a_bidirectional_character() {
    let (view, _) = fixtures::hostile();
    let rt = runtime(scenes::shell(view));
    let tree = Tree::of(&rt);
    let row = tree.name_of(&keys::row(0)).expect("the row");
    assert!(!row.chars().any(unsafe_char), "{row:?}");
    assert!(row.chars().count() < 400, "{}", row.chars().count());
}

#[test]
fn the_keys_hold_no_text_from_outside() {
    for rt in [hostile_report(), {
        let (view, _) = fixtures::hostile();
        runtime(scenes::shell(view))
    }] {
        for node in Tree::of(&rt).walk() {
            if let Some(key) = node.author_id() {
                assert!(
                    key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
                    "{key:?}"
                );
            }
        }
    }
}

#[test]
fn no_line_is_longer_than_the_model_cuts_it() {
    // About 5,000 characters in every text, so each cut of the model is reached.
    let (view, raw) = fixtures::hostile_of(40);
    assert!(raw.question.chars().count() > 5_000, "the input is long");
    let rt = runtime(scenes::reporting(view, raw));
    let longest = all_words(&rt)
        .iter()
        .map(|w| w.chars().count())
        .max()
        .unwrap_or(0);
    assert!(
        (3_000..=4_200).contains(&longest),
        "the longest drawn line is cut near 4,000 characters, not {longest}"
    );
}

#[test]
fn the_cost_check_and_a_refused_start_are_cleaned_too() {
    let (mut view, _) = fixtures::hostile();
    let mut m = scenes::shell(view.clone());
    m.discussions.page.pane = Pane::New;
    m.discussions.page.form.question = "A question".into();
    m.discussions.page.form.criteria = "One".into();
    m.discussions.page.form.chosen = vec!["planner".into()];
    let request = m
        .discussions
        .page
        .form
        .request(&view.helpers)
        .expect("a complete form");
    let hostile = || fixtures::HOSTILE.to_owned();
    view.estimate = EstimateSlot::answered(
        request.clone(),
        CallResult::Done(RawEstimate {
            plan: format!("{}\n{}", hostile(), hostile()),
            advice: vec![hostile()],
            max_calls: 1,
            round_floor_tokens: 1,
        }),
    );
    view.start = StartSlot::answered(
        request,
        CallResult::<tole_desktop_model::discussions::RawStarted>::Refused {
            status: 400,
            message: hostile(),
        },
    );
    m.set_discussions(view);
    let rt = runtime(m);
    assert_clean(&rt, "form");
    let tree = Tree::of(&rt);
    assert!(
        tree.words().iter().any(|w| w.contains("The server said: ")),
        "the refusal is said, cleaned"
    );
    assert!(tree.key(&keys::estimate_line(0)).is_some());
}

#[test]
fn a_press_names_the_exact_discussion_whatever_its_text_looks_like() {
    let (view, _) = fixtures::hostile();
    let mut rt = runtime(scenes::shell(view));
    press(&mut rt, &keys::row(0));
    assert_eq!(
        rt.state.shell.take_discussions_call(),
        Some(DiscussionsCall::Select(Some(fixtures::id("hostile"))))
    );
}
