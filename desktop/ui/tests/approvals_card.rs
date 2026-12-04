//! The approval card (boards S4 and S5) through the accessibility tree: every
//! kind of request and the states of a card. The words and the care are
//! compared with the model's own card. The answers are in `approvals_answers`.

mod approvals_common;
mod common;

use approvals_common::{answers, card_of, has, open};
use common::{press, Tree};
use rune::accesskit::Role;
use tole_desktop_model::approvals::{
    strings, Button, CardState, Outcome, BUTTONS, MAX_DISPLAY_CHARS,
};
use tole_rune_ui::approvals::keys;
use tole_rune_ui::scenes;

fn names() -> Vec<&'static str> {
    scenes::all()
        .into_iter()
        .map(|s| s.name)
        .filter(|n| n.starts_with("approvals-card-"))
        .collect()
}

#[test]
fn every_card_says_what_the_model_says_in_the_models_words() {
    for name in names() {
        let rt = open(name);
        let card = card_of(&rt);
        let tree = Tree::of(&rt);
        let region = tree
            .key(&keys::card(&card.id))
            .unwrap_or_else(|| panic!("{name}"));
        assert_eq!(region.role(), Role::Region);
        assert_eq!(
            tree.name(region).as_deref(),
            Some(card.title.as_str()),
            "{name}"
        );
        for text in [
            card.subject.as_str(),
            card.where_line,
            // The pill: the effect while it waits, how it ended after.
            match card.state {
                CardState::Decided(o) => strings::outcome_label(o),
                _ => card.effect_line,
            },
        ] {
            assert!(has(&rt, text), "{name}: {text:?}");
        }
        for text in [card.waits_line.clone(), card.origin.clone()]
            .into_iter()
            .flatten()
        {
            assert!(has(&rt, &text), "{name}: {text:?}");
        }
        for text in card
            .notes
            .iter()
            .copied()
            .chain(card.warning)
            .chain(card.preview_note)
            .chain(card.state_note)
        {
            assert!(has(&rt, text), "{name}: {text:?}");
        }
        for told in &card.also_told {
            assert!(has(&rt, told), "{name}");
        }
    }
}

#[test]
fn the_answers_are_the_models_two_buttons_in_its_order_and_never_a_third() {
    for name in names() {
        let rt = open(name);
        let card = card_of(&rt);
        let tree = Tree::of(&rt);
        let drawn = answers(&tree);
        if card.answerable() {
            let want: Vec<String> = BUTTONS
                .iter()
                .map(|b| strings::button_label(*b).to_owned())
                .collect();
            assert_eq!(drawn, want, "{name}");
            for b in BUTTONS {
                let node = tree.key(&keys::answer(&card.id, b)).unwrap();
                assert_eq!(node.role(), Role::Button);
                assert!(!node.is_disabled());
            }
        } else {
            assert!(
                drawn.is_empty(),
                "{name}: buttons on a card that cannot be answered"
            );
        }
        // No permanent allow, whatever the care level.
        for w in &drawn {
            assert!(!w.to_lowercase().contains("always"), "{name}: {w}");
        }
    }
}

#[test]
fn each_kind_of_request_is_titled_and_worded_by_the_model() {
    let kinds = [
        ("approvals-card-create", "Tole wants to create a file"),
        ("approvals-card-replace", "Tole wants to replace a file"),
        ("approvals-card-delete", "Tole wants to delete a file"),
        ("approvals-card-command", "Tole wants to run a program"),
        (
            "approvals-card-unknown",
            "Tole wants to use a tool it cannot describe",
        ),
        ("approvals-card-helper", "Tole wants to run a program"),
    ];
    for (name, title) in kinds {
        let rt = open(name);
        assert_eq!(card_of(&rt).title, title, "{name}");
        let tree = Tree::of(&rt);
        assert!(
            tree.with_role(Role::Heading)
                .iter()
                .any(|h| tree.name(h).as_deref() == Some(title)),
            "{name}"
        );
    }
    // A delete says that it always asks; the others do not.
    assert!(has(&open("approvals-card-delete"), strings::DELETE_NOTE));
    assert!(!has(&open("approvals-card-create"), strings::DELETE_NOTE));
    // Text Tole wrote is flagged, a command is not.
    assert!(has(
        &open("approvals-card-create"),
        strings::WARNING_MODEL_TEXT
    ));
    assert!(!has(
        &open("approvals-card-command"),
        strings::WARNING_MODEL_TEXT
    ));
    // An unknown tool is the most careful sentence.
    let unknown = open("approvals-card-unknown");
    assert!(has(&unknown, card_of(&unknown).effect_line));
}

#[test]
fn a_file_outside_the_working_folder_says_so_in_the_title_and_the_where_line() {
    let rt = open("approvals-card-outside");
    let card = card_of(&rt);
    assert!(card.outside_folder);
    assert!(card.title.ends_with(strings::OUTSIDE_SUFFIX));
    // The title is the card's heading, and the region is named by it.
    let tree = Tree::of(&rt);
    assert!(
        tree.with_role(Role::Heading)
            .iter()
            .any(|h| tree.name(h).as_deref() == Some(card.title.as_str())),
        "{}",
        card.title
    );
    assert_eq!(
        tree.name_of(&keys::card(&card.id)).as_deref(),
        Some(card.title.as_str())
    );
    assert!(has(&rt, strings::OUTSIDE_WHERE));
}

#[test]
fn a_request_from_a_helper_says_so_and_a_notification_is_listed() {
    let rt = open("approvals-card-helper");
    assert!(has(&rt, &strings::from_helper("researcher")));
    assert!(has(&rt, &strings::also_told("gateway")));
    assert!(has(&rt, strings::LABEL_ALSO_TOLD));
}

#[test]
fn a_cut_preview_says_it_is_cut_in_the_cards_words() {
    let rt = open("approvals-card-create");
    assert!(has(&rt, &strings::more_lines(Some(9))));
    assert!(has(&rt, strings::PREVIEW_CUT));
    // The server's marker itself is never drawn as content.
    assert!(!Tree::of(&rt)
        .words()
        .iter()
        .any(|w| w.contains("see the full description")));
    // A diff shows what is added and what is removed.
    let rt = open("approvals-card-replace");
    let words = Tree::of(&rt).words();
    assert!(words.iter().any(|w| w == "+") && words.iter().any(|w| w == "-"));
    assert!(words.iter().any(|w| w == "Meeting on Monday"));
    assert!(words.iter().any(|w| w == "Meeting on Tuesday"));
}

#[test]
fn a_target_of_eleven_hundred_characters_is_drawn_as_the_model_cut_it() {
    let rt = open("approvals-card-long-target");
    let card = card_of(&rt);
    assert!(card.subject_cut);
    // The fixture is 1,500 characters; what is drawn is the model's bound:
    // no more than `MAX_DISPLAY_CHARS` of the target (head and tail), plus the
    // marker that names the cut.
    let kept = card.subject.chars().filter(|c| *c == 'x').count();
    assert!(
        kept <= MAX_DISPLAY_CHARS && kept > MAX_DISPLAY_CHARS / 2,
        "{kept} of the 1,500 characters drawn"
    );
    assert!(
        card.subject.chars().count() <= MAX_DISPLAY_CHARS + 100,
        "{} characters drawn",
        card.subject.chars().count()
    );
    assert!(card.subject.contains("more characters"), "{}", card.subject);
    assert!(has(&rt, &card.subject));
    // Still answerable, with the buttons before the technical details.
    let tree = Tree::of(&rt);
    let order: Vec<_> = tree
        .walk()
        .iter()
        .filter_map(|n| n.author_id().map(str::to_owned))
        .collect();
    let at = |key: String| order.iter().position(|k| *k == key).unwrap();
    assert!(at(keys::answer(&card.id, Button::AllowOnce)) < at(keys::details(&card.id)));
}

/// What the model escapes (`summary::is_hidden`, the characters tole-core's
/// `sanitize::is_unsafe` escapes): any control, soft hyphen, bidirectional and
/// zero-width character, the word joiner and invisible operators, the
/// separators, the Hangul and Braille blanks, the byte order mark and the tag
/// characters. Not the narrower set a test of its own would think of.
fn model_hides(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180e}'
                | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}'
                | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

#[test]
fn a_hostile_target_is_drawn_with_its_marks_visible_and_nothing_hidden() {
    for name in ["approvals-card-hostile-target", "approvals-page-hostile"] {
        let rt = open(name);
        let words = Tree::of(&rt).words();
        for w in &words {
            for c in w.chars() {
                assert!(!model_hides(c), "{name}: {w:?} holds {c:?}");
            }
        }
    }
    let rt = open("approvals-card-hostile-target");
    let card = card_of(&rt);
    // The fixture carries each of these (the test is not about text that has
    // nothing in it): the card shows every one as its visible escape.
    for escape in [
        "\\u{202e}",
        "\\u{200b}",
        "\\u{2060}",
        "\\u{61c}",
        "\\u{2028}",
        "\\u{2029}",
        "\\u{7}",
    ] {
        assert!(card.subject.contains(escape), "{escape}: {}", card.subject);
    }
    assert!(has(&rt, &card.subject));
}

#[test]
fn the_technical_details_open_for_one_card_and_close_again() {
    let mut rt = open("approvals-card-create");
    let id = card_of(&rt).id;
    let key = keys::details(&id);
    let tree = Tree::of(&rt);
    assert_eq!(tree.name_of(&key).as_deref(), Some(strings::SHOW_DETAILS));
    assert!(!has(&rt, strings::DETAIL_FINGERPRINT));
    press(&mut rt, &key);
    let tree = Tree::of(&rt);
    assert_eq!(tree.name_of(&key).as_deref(), Some(strings::HIDE_DETAILS));
    assert_eq!(tree.key(&key).unwrap().is_expanded(), Some(true));
    let card = card_of(&rt);
    for row in &card.details {
        assert!(has(&rt, row.label), "{}", row.label);
        assert!(has(&rt, &row.value), "{}: {}", row.label, row.value);
    }
    assert!(has(&rt, strings::NOT_REPORTED));
    // The answers are still there, above them.
    assert_eq!(answers(&tree).len(), 2);
    press(&mut rt, &key);
    assert!(!has(&rt, strings::DETAIL_FINGERPRINT));
    assert_eq!(
        Tree::of(&rt).name_of(&key).as_deref(),
        Some(strings::SHOW_DETAILS)
    );
}

#[test]
fn another_card_starts_with_its_details_closed() {
    let mut rt = open("approvals-page-three-waiting");
    let first = card_of(&rt).id;
    press(&mut rt, &keys::details(&first));
    assert!(has(&rt, strings::DETAIL_REQUEST_ID));
    press(&mut rt, &keys::row("apr-4"));
    assert_ne!(card_of(&rt).id, first);
    assert!(!has(&rt, strings::DETAIL_REQUEST_ID));
    // And the first one is closed again when it comes back: they open for one.
    press(&mut rt, &keys::row(&first));
    assert!(!has(&rt, strings::DETAIL_REQUEST_ID));
}

#[test]
fn a_card_that_ended_is_not_answerable_whatever_its_kind() {
    for (name, outcome) in [
        ("approvals-card-allowed", Outcome::Allowed),
        ("approvals-card-expired", Outcome::Expired),
    ] {
        let rt = open(name);
        let card = card_of(&rt);
        assert_eq!(card.state, CardState::Decided(outcome), "{name}");
        assert!(answers(&Tree::of(&rt)).is_empty(), "{name}");
        assert!(card.waits_line.is_none());
    }
    // How it ended is the pill; an expired one says it counted as not allowed.
    assert!(has(&open("approvals-card-expired"), strings::EXPIRED_NOTE));
}
