//! Text from outside on the Automations page: names, ids, schedules, zones,
//! folders, the server's next-run text, run lines, their output and the words
//! of a failed read or a refused switch. The model cleans every string before
//! it reaches a view (`printable`); this drives the hostile scene through the
//! window and reads the whole tree, and checks that a press still names the
//! exact job it was made on.

mod common;

use common::{press, runtime, Tree};
use rune::accesskit::Role;
use tole_desktop_model::strings;
use tole_desktop_model::{AutomationId, Load, Notice};
use tole_rune_ui::automations::{fixtures, keys, scenes::shell, AutomationsCall};

/// A character that hides, reorders or controls text.
fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'
                | '\u{2066}'..='\u{2069}'
                | '\u{061C}'
                | '\u{FEFF}'
                | '\u{2028}'
                | '\u{2029}'
        )
}

fn hostile() -> rune::Runtime<common::App> {
    runtime(shell(fixtures::hostile()))
}

#[test]
fn nothing_the_tree_holds_has_a_control_or_a_bidirectional_character() {
    let rt = hostile();
    let tree = Tree::of(&rt);
    let words = tree.words();
    assert!(
        words.len() > 40,
        "the hostile page is drawn: {}",
        words.len()
    );
    for w in &words {
        assert!(!w.chars().any(unsafe_char), "an unsafe character in {w:?}");
    }
    for node in tree.walk() {
        for text in [node.label(), node.value(), node.description()]
            .into_iter()
            .flatten()
        {
            assert!(!text.chars().any(unsafe_char), "{text:?}");
        }
    }
}

#[test]
fn the_keys_hold_no_text_from_outside() {
    let rt = hostile();
    for node in Tree::of(&rt).walk() {
        if let Some(key) = node.author_id() {
            assert!(
                key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
                "{key:?}"
            );
        }
    }
}

#[test]
fn no_name_or_line_is_longer_than_the_model_cuts_it() {
    let rt = hostile();
    let tree = Tree::of(&rt);
    let rows = rt.state.shell.automations.page.rows.len();
    assert_eq!(rows, 5);
    for at in 0..rows {
        let name = tree.name_of(&keys::switch(at)).unwrap();
        assert!(name.chars().count() <= 80, "{}", name.chars().count());
        // One sentence of a row: the model's cells, each cut by the model.
        let row = tree.name_of(&keys::row(at)).unwrap();
        assert!(
            row.chars().count() < 80 + 2 * 120 + 256 + 4 * 100,
            "{}",
            row.chars().count()
        );
    }
    for w in tree.words() {
        assert!(
            w.chars().count() <= 1_200,
            "a line of {} characters",
            w.chars().count()
        );
    }
}

#[test]
fn the_failed_switch_words_are_the_servers_cleaned_and_a_notice_with_a_dismiss_button() {
    let rt = hostile();
    let tree = Tree::of(&rt);
    let notice = rt.state.shell.automations.page.notice.clone().unwrap();
    let Notice::Failed(why) = &notice else {
        panic!("expected a failure notice: {notice:?}");
    };
    assert!(!why.chars().any(unsafe_char));
    assert!(why.contains("second line"), "the words stay, cleaned");
    assert!(tree
        .name_of(&keys::notice(0))
        .unwrap()
        .ends_with(why.as_str()));
    assert_eq!(tree.key(keys::DISMISS).unwrap().role(), Role::Button);
}

#[test]
fn a_press_names_the_exact_id_even_when_two_ids_look_the_same_once_cleaned() {
    let mut rt = hostile();
    let rows = rt.state.shell.automations.page.rows.clone();
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows[0].id.display(),
        rows[2].id.display(),
        "they look the same"
    );
    assert_ne!(rows[0].id, rows[2].id);
    let twin = AutomationId::new(&fixtures::twin_id());
    press(&mut rt, &keys::row(2));
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::Select(twin.clone()))
    );
    let first = AutomationId::new(&fixtures::hostile_text("id-odd"));
    press(&mut rt, &keys::row(0));
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::Select(first))
    );
    // The long id is sent whole, never the cut one that is drawn.
    let long = AutomationId::new(&"x".repeat(5_000));
    press(&mut rt, &keys::switch(1));
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::SetEnabled {
            id: long,
            enabled: true
        })
    );
    // Distinct elements for the look-alikes: each press reached its own.
    assert_ne!(keys::row(0), keys::row(2));
}

#[test]
fn the_link_to_approvals_carries_the_request_the_model_kept_for_the_run() {
    let mut rt = hostile();
    // The scene opens with the first row picked, so the history is its own.
    let first = AutomationId::new(&fixtures::hostile_text("id-odd"));
    assert_eq!(
        rt.state.shell.automations.page.selected,
        Some(first.clone())
    );
    let entries = rt.state.shell.automations.page.history.clone();
    let link = entries[0].approval_link().map(str::to_owned);
    assert_eq!(link.as_deref(), Some("apr-1"), "cleaned by the model");
    // Picking the open row again is a fresh read: its history is not wiped.
    press(&mut rt, &keys::row(0));
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::Select(first))
    );
    assert_eq!(rt.state.shell.automations.page.history.len(), entries.len());
    assert_eq!(rt.state.shell.automations.history.load, Load::Ready);
    press(&mut rt, &keys::open(0));
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::OpenInApprovals("apr-1".to_owned()))
    );
}

#[test]
fn a_name_that_cleans_to_nothing_still_names_its_switch_and_its_row() {
    let rt = hostile();
    let tree = Tree::of(&rt);
    let rows = &rt.state.shell.automations.page.rows;
    assert_eq!(rows[3].id.as_str(), fixtures::BLANK_ID);
    assert_eq!(rows[4].id.as_str(), fixtures::NAMELESS_ID);
    // The id stands in for the name, and where that is empty too, the word.
    let want = [(3, fixtures::BLANK_ID), (4, strings::automations::UNNAMED)];
    for (at, name) in want {
        assert_eq!(rows[at].name, name, "row {at}");
        assert_eq!(tree.name_of(&keys::switch(at)).as_deref(), Some(name));
        let row = tree.name_of(&keys::row(at)).unwrap();
        assert!(row.starts_with(name), "{row:?}");
    }
    // No switch of the page is nameless.
    for at in 0..rows.len() {
        let name = tree.name_of(&keys::switch(at)).unwrap_or_default();
        assert!(
            !name.trim().is_empty(),
            "the switch of row {at} has no name"
        );
    }
}

#[test]
fn a_run_with_a_status_nobody_taught_the_model_is_named_and_not_a_pass() {
    let rt = hostile();
    let tree = Tree::of(&rt);
    let words = tree.words();
    assert!(
        words
            .iter()
            .any(|w| w.contains("Unknown result (weird [0m)")),
        "{words:?}"
    );
    assert!(!words
        .iter()
        .any(|w| w.contains("Passed") && w.contains("weird")));
}
