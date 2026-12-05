//! Text from outside the window (a task's words, a tool's name and target, a
//! tab's title, an answer) reaches the screen and the accessibility tree only
//! after the model cleaned it, and nothing it says makes an element that opens
//! an address or loads an image.

mod common;
mod task_support;

use common::{press, Tree};
use rune::accesskit::Role;
use task_support::*;
use tole_desktop_model::task::MAX_TITLE_CHARS;
use tole_rune_ui::scenes;
use tole_rune_ui::task::fixtures::hostile;
use tole_rune_ui::task::keys;
use tole_rune_ui::task::OpenTask;

/// A character no text drawn for the owner may hold: the model's own
/// predicate (`is_hidden_char`, the one the other hostile tests use), except a
/// line break and a tab, which are layout in the owner's words and in an answer.
fn loose(c: char) -> bool {
    c != '\n' && c != '\t' && tole_desktop_model::is_hidden_char(c)
}

fn assert_clean(label: &str, words: &[String]) {
    for word in words {
        assert!(
            !word.chars().any(loose),
            "{label}: {word:?} still holds a loose character"
        );
    }
}

/// The hostile task with its "Working" group open and the technical details
/// of its steps shown: the tool's name and target are on screen.
fn with_details() -> rune::Runtime<common::App> {
    let mut rt = open(shell_one(hostile().sim(false)));
    press(&mut rt, &keys::group(1));
    press(&mut rt, &keys::technical(1));
    rt
}

#[test]
fn the_tool_and_target_of_a_step_are_drawn_clean_in_the_details() {
    let rt = with_details();
    let tech = element(&rt, &keys::step_tech(1, 0)).expect("the technical line is drawn");
    let line = tech.text.expect("a text");
    assert_eq!(
        line, "read_file ..\\..\\secret .txt",
        "the name and the target as the model cleans them: what is hidden is \
         dropped, a control character is a space"
    );
    let step = Tree::of(&rt).name_of(&keys::step(1, 0)).expect("a step");
    assert!(step.starts_with("Read ..\\..\\secret .txt"), "{step}");
    let all: Vec<String> = Tree::of(&rt).words();
    assert_clean("details", &all);
    let drawn: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert_clean("details on screen", &drawn);
    let labels: Vec<String> = rt.elements().into_iter().filter_map(|e| e.label).collect();
    assert_clean("details labels", &labels);
}

#[test]
fn the_words_on_screen_and_in_the_tree_hold_no_loose_characters() {
    let rt = with_details();
    let tree = Tree::of(&rt);
    assert_clean("tree", &tree.words());
    let drawn: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(!drawn.is_empty());
    assert_clean("screen", &drawn);
    let labels: Vec<String> = rt.elements().into_iter().filter_map(|e| e.label).collect();
    assert_clean("labels", &labels);
    // The owner's prompt is there, whole, with its second line.
    assert!(drawn
        .iter()
        .any(|t| t.contains("evil") && t.contains("second line")));
}

#[test]
fn nothing_in_an_answer_makes_a_link_an_image_or_a_control_of_its_own() {
    let rt = open(shell_one(hostile().sim(false)));
    let tree = Tree::of(&rt);
    assert!(tree.with_role(Role::Link).is_empty());
    assert!(tree.with_role(Role::Image).is_empty());
    for e in rt.elements() {
        assert!(
            !matches!(e.role, "link" | "image" | "img"),
            "{:?} has role {}",
            e.key,
            e.role
        );
    }
}

#[test]
fn a_hostile_tab_title_is_cleaned_and_cut() {
    let sim = hostile().sim(false);
    let mut rt = open(host_shell(&[(ID, &sim)]));
    let long = format!("report \u{202e}fdp.exe\u{202c}\u{0007}{}", "x".repeat(400));
    rt.state.shell.task.set_open(vec![OpenTask {
        id: ID.to_owned(),
        title: Some(long),
    }]);
    rt.state
        .shell
        .task
        .set_view(ID, tole_desktop_model::task::TaskView::empty(false));
    rt.invalidate();
    common::settle(&mut rt);
    let title = page(&rt).tab_title(0).expect("a title");
    assert!(!title.chars().any(loose), "{title:?}");
    assert_eq!(
        title.chars().count(),
        MAX_TITLE_CHARS,
        "cut to the model's limit, ellipsis included"
    );
    assert!(title.ends_with('\u{2026}'), "{title:?}");
    let name = Tree::of(&rt).name_of(&keys::tab(0)).expect("a name");
    assert!(!name.chars().any(loose));
    assert_eq!(name, title, "the tab is named by its cleaned title");
    let close = Tree::of(&rt).name_of(&keys::close_tab(0)).expect("a name");
    assert!(!close.chars().any(loose), "{close:?}");
    assert_eq!(close, tole_desktop_model::strings::task::close_tab(&title));
}

#[test]
fn an_id_outside_the_serves_rule_is_never_opened_and_never_reaches_a_key() {
    let sim = hostile().sim(false);
    let mut rt = open(host_shell(&[(ID, &sim)]));
    let bad = [
        "t\u{202e}1",
        "a\u{0000}b",
        "../x",
        "tab\u{3164}",
        "",
        &"x".repeat(65),
    ];
    // The hostile ones come first: they must be dropped before the cap of
    // three open tasks, or the good one would be lost behind them.
    let mut open: Vec<OpenTask> = bad
        .iter()
        .map(|id| OpenTask {
            id: (*id).to_owned(),
            title: Some("hostile".to_owned()),
        })
        .collect();
    open.push(OpenTask {
        id: ID.to_owned(),
        title: None,
    });
    rt.state.shell.task.set_open(open);
    rt.state
        .shell
        .task
        .set_view(ID, tole_desktop_model::task::TaskView::empty(false));
    rt.invalidate();
    common::settle(&mut rt);
    let ids: Vec<&str> = page(&rt).open().iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, [ID], "only the valid id is open");
    assert_eq!(page(&rt).shown(), Some(ID));
    for e in rt.elements() {
        let key = e.key.unwrap_or_default();
        assert!(!key.chars().any(loose), "key {key:?}");
        assert!(key.len() < 100, "key {key:?} is long");
    }
    let tree = Tree::of(&rt);
    for node in tree.walk() {
        let author = node.author_id().unwrap_or_default();
        assert!(!author.chars().any(loose), "author id {author:?}");
    }
}

#[test]
fn the_hostile_scene_is_one_of_the_scenes_the_harness_captures() {
    assert!(scenes::all().iter().any(|s| s.name == "task-hostile"));
}
