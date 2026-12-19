//! The side panel of the task page, as the accessibility tree, the keyboard and
//! the elements on screen show it: the four tabs and what each says in each
//! state, the Files search and sort, the bounds on what is drawn, the button
//! that hides it, and text from outside (prompts, paths) drawn clean and never
//! put into a key.

mod common;
mod task_support;

use common::{press, settle, tab, Tree};
use rune::accesskit::{Role, Toggled};
use task_support::*;
use tole_desktop_model::is_hidden_char;
use tole_desktop_model::strings::panel as words;
use tole_desktop_model::task::{PanelTab, PANEL_TABS, VISIBLE_ROWS};
use tole_rune_ui::scenes;
use tole_rune_ui::task::keys;

/// A runtime on the scene called `name`.
fn scene(name: &str) -> rune::Runtime<common::App> {
    let scene = scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"));
    open(scene.model)
}

fn said(rt: &rune::Runtime<common::App>, key: &str) -> Option<String> {
    Tree::of(rt).name_of(key)
}

/// The names of the rows of the list (by their place) that are drawn.
fn rows(rt: &rune::Runtime<common::App>) -> Vec<String> {
    let tree = Tree::of(rt);
    (0..VISIBLE_ROWS + 5)
        .map_while(|at| tree.name_of(&keys::panel_row(at)))
        .collect()
}

#[test]
fn the_panel_has_four_named_tabs_and_the_chosen_one_is_checked() {
    let mut rt = scene("task-panel-changes");
    let tree = Tree::of(&rt);
    let list = tree.key(keys::PANEL_TABS).expect("the tab list");
    assert_eq!(list.role(), Role::TabList);
    assert_eq!(tree.name(list).as_deref(), Some(words::NAME));
    for t in PANEL_TABS {
        let key = keys::panel_tab(t);
        assert_eq!(tree.name_of(&key).as_deref(), Some(t.label()), "{t:?}");
        assert_eq!(tree.key(&key).unwrap().role(), Role::Tab);
        let checked = tree.key(&key).unwrap().toggled() == Some(Toggled::True);
        assert_eq!(checked, t == PanelTab::Changes, "{t:?}");
    }
    // A press chooses another tab, and sends nothing to a driver.
    press(&mut rt, &keys::panel_tab(PanelTab::History));
    assert_eq!(
        page(&rt).pane(ID).unwrap().panel.selected(),
        PanelTab::History
    );
    assert!(
        page_calls(&mut rt).is_empty(),
        "choosing a tab is the window's"
    );
    assert!(
        said(&rt, &keys::panel_row(0)).is_some(),
        "the prompts are listed"
    );
}

fn page_calls(
    rt: &mut rune::Runtime<common::App>,
) -> Vec<(String, tole_desktop_model::task::TaskCall)> {
    rt.state.shell.task.take_calls()
}

#[test]
fn changes_list_the_files_with_what_was_done_and_count_the_rest() {
    let rt = scene("task-panel-changes");
    let got = rows(&rt);
    assert_eq!(
        got,
        [
            "notes/summary.md, edited",
            "notes/old.md, deleted",
            "notes/a.md, edited",
        ],
        "latest first, one row per file, the refused write and the program not listed"
    );
    assert_eq!(
        said(&rt, keys::PANEL_SUMMARY).as_deref(),
        Some("3 changed files")
    );
    let note = said(&rt, keys::PANEL_NOTE).expect("the line about the other change");
    assert!(note.starts_with("1 other change was made"), "{note}");
}

#[test]
fn changes_made_only_by_programs_are_counted_never_read_as_nothing() {
    let rt = scene("task-panel-changes-programs-only");
    assert!(rows(&rt).is_empty(), "no file to list");
    assert!(
        said(&rt, keys::PANEL_STATE).is_none(),
        "not 'nothing here yet'"
    );
    let note = said(&rt, keys::PANEL_NOTE).expect("the count of the other changes");
    assert!(note.starts_with("2 other changes were made"), "{note}");
    assert_eq!(
        said(&rt, keys::PANEL_SUMMARY).as_deref(),
        Some("0 changed files")
    );
}

#[test]
fn each_state_of_a_tab_says_what_it_is_in_the_models_words() {
    let state = |name: &str| said(&scene(name), keys::PANEL_STATE);
    assert_eq!(
        state("task-panel-files-empty").as_deref(),
        Some(tole_desktop_model::strings::done::FILES_EMPTY)
    );
    assert_eq!(
        state("task-panel-files-unavailable").as_deref(),
        Some(words::FILES_UNAVAILABLE)
    );
    assert_eq!(
        state("task-panel-usage-unknown").as_deref(),
        Some(words::NOT_READ)
    );
    assert_eq!(
        state("task-panel-changes-reading").as_deref(),
        Some(words::READING)
    );
    assert_eq!(
        state("task-panel-changes-empty").as_deref(),
        Some(tole_desktop_model::strings::PANEL_EMPTY)
    );
    assert_eq!(
        state("task-panel-history-empty").as_deref(),
        Some(tole_desktop_model::strings::PANEL_EMPTY)
    );
    let failed = state("task-panel-usage-failed").expect("the failure");
    assert!(failed.starts_with(words::FAILED_PREFIX), "{failed}");
    assert!(failed.ends_with("the serve is not connected"));
    assert_eq!(
        state("task-panel-files-no-match").as_deref(),
        Some(words::NO_MATCH)
    );
}

#[test]
fn rows_that_may_be_old_or_not_all_of_them_say_so() {
    let rt = scene("task-panel-changes-stale");
    assert_eq!(said(&rt, keys::PANEL_STALE).as_deref(), Some(words::STALE));
    assert_eq!(rows(&rt).len(), 3, "the rows stay, marked");
    let rt = scene("task-panel-changes-partial");
    assert_eq!(
        said(&rt, keys::PANEL_PARTIAL).as_deref(),
        Some(words::PARTIAL_READING)
    );
    let rt = scene("task-panel-history-cut");
    assert_eq!(
        said(&rt, keys::PANEL_PARTIAL).as_deref(),
        Some("Partial: showing the latest 200")
    );
    assert_eq!(rows(&rt).len(), 200, "bounded to the latest 200 prompts");
}

#[test]
fn usage_says_not_reported_for_what_the_serve_did_not_report() {
    let rt = scene("task-panel-usage");
    let line = |rt: &rune::Runtime<common::App>, at| said(rt, &keys::panel_usage(at));
    assert_eq!(
        line(&rt, 0).as_deref(),
        Some("Read by the model: 41,250 tokens")
    );
    assert_eq!(
        line(&rt, 1).as_deref(),
        Some("Written by the model: 3,104 tokens")
    );
    assert_eq!(line(&rt, 2).as_deref(), Some("Context: 48%"));
    assert_eq!(line(&rt, 3).as_deref(), Some("Cost: $0.0123"));
    let rt = scene("task-panel-usage-partly-reported");
    assert_eq!(
        line(&rt, 0).as_deref(),
        Some("Read by the model: 900 tokens")
    );
    for at in 1..4 {
        let said = line(&rt, at).expect("a line");
        assert!(said.ends_with(words::NOT_REPORTED), "{said}");
        assert!(
            !said.contains('0') || at == 0,
            "no zero for the unknown: {said}"
        );
    }
}

#[test]
fn the_files_search_filters_by_what_is_typed_and_the_sort_button_walks_the_orders() {
    let mut rt = scene("task-panel-files");
    assert_eq!(rows(&rt).len(), 5);
    assert_eq!(said(&rt, keys::PANEL_SUMMARY).as_deref(), Some("5 files"));
    assert_eq!(
        rows(&rt)[0],
        "2026-06-invoice-01.pdf, 48.2 kB",
        "newest first"
    );
    assert_eq!(rows(&rt)[4], "scan 0413.pdf", "a file with no time is last");
    press(&mut rt, keys::PANEL_SEARCH_INPUT);
    type_text(&mut rt, "scan");
    assert_eq!(page(&rt).pane(ID).unwrap().panel.files_search(), "scan");
    assert_eq!(rows(&rt).len(), 2);
    assert_eq!(said(&rt, keys::PANEL_SUMMARY).as_deref(), Some("2 files"));
    // A search that matches nothing keeps the box, so it can be cleared.
    type_text(&mut rt, " nothing");
    assert_eq!(
        said(&rt, keys::PANEL_STATE).as_deref(),
        Some(words::NO_MATCH)
    );
    assert!(said(&rt, keys::PANEL_SEARCH_INPUT).is_some());
    // Clearing the search brings the rows back; the sort button reorders them.
    rt.state.shell.task.panel_search_mut(ID).replace_text("");
    rt.state.shell.task.panel_search_changed(ID);
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rows(&rt).len(), 5);
    press(&mut rt, keys::PANEL_SORT);
    assert_eq!(said(&rt, keys::PANEL_SORT).as_deref(), Some("Sort: Path"));
    assert_eq!(rows(&rt)[0], "2026-06-invoice-01.pdf, 48.2 kB");
    assert_eq!(rows(&rt)[3], "scan 0412.pdf, 1.3 MB");
    press(&mut rt, keys::PANEL_SORT);
    assert_eq!(said(&rt, keys::PANEL_SORT).as_deref(), Some("Sort: Newest"));
}

#[test]
fn a_space_typed_inside_a_name_stays_in_the_box() {
    let mut rt = scene("task-panel-files");
    press(&mut rt, keys::PANEL_SEARCH_INPUT);
    type_text(&mut rt, "scan ");
    assert_eq!(
        rt.state.shell.task.pane(ID).unwrap().search.text,
        "scan ",
        "a trailing space is the owner's next character"
    );
    type_text(&mut rt, "0412");
    assert_eq!(rows(&rt), ["scan 0412.pdf, 1.3 MB"]);
}

#[test]
fn a_long_file_list_draws_at_most_the_bound_and_says_how_many_more() {
    let rt = scene("task-panel-files-cut");
    assert_eq!(rows(&rt).len(), VISIBLE_ROWS);
    let more = said(&rt, keys::PANEL_NOTE).expect("the line for the rest");
    let kept = tole_desktop_model::task::MAX_FILE_ROWS - VISIBLE_ROWS;
    assert_eq!(more, words::more_files_text(kept));
    assert_eq!(
        said(&rt, keys::PANEL_PARTIAL).as_deref(),
        Some(
            words::partial_text(tole_desktop_model::task::Partial::Cut(
                tole_desktop_model::task::MAX_FILE_ROWS
            ))
            .as_str()
        )
    );
}

#[test]
fn hiding_the_panel_leaves_a_button_that_shows_it_again_and_the_keyboard_follows() {
    let mut rt = scene("task-panel-files");
    assert!(element(&rt, keys::PANEL_BODY).is_some());
    assert_eq!(said(&rt, keys::PANEL_TOGGLE).as_deref(), Some(words::HIDE));
    press(&mut rt, keys::PANEL_TOGGLE);
    assert!(element(&rt, keys::PANEL_BODY).is_none());
    assert!(element(&rt, &keys::panel_tab(PanelTab::Files)).is_none());
    assert_eq!(said(&rt, keys::PANEL_TOGGLE).as_deref(), Some(words::SHOW));
    // The page still draws, and Tab still reaches the one button.
    assert!(element(&rt, &keys::composer_input(ID)).is_some());
    // Real Tab presses walk the model's order, which has the one button and
    // none of the hidden panel's stops; the press left the focus on it.
    let shell = &rt.state.shell;
    let want: Vec<String> = tole_rune_ui::focus::order(shell)
        .iter()
        .filter_map(|s| tole_rune_ui::focus::key(s, shell))
        .collect();
    assert!(!want.iter().any(|k| k == &keys::panel_tab(PanelTab::Files)));
    let from = want
        .iter()
        .position(|k| k == keys::PANEL_TOGGLE)
        .expect("the button");
    let expected: Vec<String> = want[from + 1..]
        .iter()
        .chain(&want[..=from])
        .cloned()
        .collect();
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    assert_eq!(seen, expected);
    press(&mut rt, keys::PANEL_TOGGLE);
    assert!(element(&rt, keys::PANEL_BODY).is_some(), "shown again");
}

#[test]
fn tab_reaches_the_panel_after_the_composer_in_the_models_order() {
    let mut rt = scene("task-panel-files");
    let shell = &rt.state.shell;
    let want: Vec<String> = tole_rune_ui::focus::order(shell)
        .iter()
        .filter_map(|s| tole_rune_ui::focus::key(s, shell))
        .collect();
    let at = |key: &str| want.iter().position(|k| k == key).expect(key);
    assert!(at(&keys::composer_input(ID)) < at(keys::PANEL_TOGGLE));
    assert!(at(keys::PANEL_TOGGLE) < at(&keys::panel_tab(PanelTab::Files)));
    assert!(at(&keys::panel_tab(PanelTab::Usage)) < at(keys::PANEL_SEARCH_INPUT));
    assert!(at(keys::PANEL_SEARCH_INPUT) < at(keys::PANEL_SORT));
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    assert_eq!(seen, want, "real Tab presses walk the model's order");
}

#[test]
fn text_from_outside_is_drawn_clean_and_never_makes_a_key() {
    for name in [
        "task-panel-hostile-changes",
        "task-panel-hostile-history",
        "task-panel-hostile-files",
    ] {
        let rt = scene(name);
        // The strict check is for the panel itself: the transcript beside it
        // keeps the line breaks of an answer, a panel row never does.
        let all = Tree::of(&rt).words_under(keys::PANEL);
        assert!(
            all.iter()
                .any(|w| w.contains("txt.exe") || w.contains("ab.txt") || w.contains("passwd")),
            "{name}: the words are drawn"
        );
        let keys_seen = rt.elements().into_iter().filter_map(|e| e.key);
        for word in all.iter().cloned().chain(keys_seen) {
            assert!(
                !word.chars().any(is_hidden_char),
                "{name}: {word:?} holds a hidden or control character"
            );
        }
    }
    // Keys carry places, not words: the same keys whatever the words are.
    let hostile = rows_keys("task-panel-hostile-changes");
    let plain = rows_keys("task-panel-changes");
    assert!(!hostile.is_empty() && !plain.is_empty());
    for key in hostile.iter().chain(plain.iter()) {
        assert!(
            key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "{key:?}"
        );
    }
}

fn rows_keys(name: &str) -> Vec<String> {
    let rt = scene(name);
    keyed(&rt, "task-panel-row-")
}

#[test]
fn a_hostile_name_is_cut_not_stretched_across_the_panel() {
    let rt = scene("task-panel-hostile-changes");
    let panel = rect(&rt, keys::PANEL);
    for at in 0..2 {
        let name = rect(&rt, &keys::panel_row_name(at));
        assert!(
            name[0] + name[2] <= panel[0] + panel[2] + 0.5,
            "row {at} runs out of the panel: {name:?} in {panel:?}"
        );
    }
}

#[test]
fn a_name_of_nothing_but_invisible_marks_is_a_word_never_a_blank_row() {
    for (name, unnamed) in [
        ("task-panel-unnamed-history", words::UNNAMED_PROMPT),
        ("task-panel-hostile-files", words::UNNAMED_FILE),
    ] {
        let rt = scene(name);
        let got = rows(&rt);
        assert!(!got.is_empty(), "{name}: rows are drawn");
        for (at, label) in got.iter().enumerate() {
            assert!(!label.trim().is_empty(), "{name}: row {at} has no label");
        }
        assert!(
            got.iter().any(|l| l.starts_with(unnamed)),
            "{name}: the unnamed one says so: {got:?}"
        );
    }
}

#[test]
fn a_change_the_transcript_cannot_name_is_counted_not_drawn_blank() {
    let rt = scene("task-panel-unnamed-changes");
    assert_eq!(rows(&rt), ["notes/a.md, edited"]);
    let note = said(&rt, keys::PANEL_NOTE).expect("the count");
    assert!(note.starts_with("1 other change was made"), "{note}");
}
