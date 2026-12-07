//! Bounds, hostile text and credentials of the Settings pages.

use super::tests::{all_words, helper, read_all, serve, state};
use super::*;
use crate::{is_hidden_char, ShellState};

#[test]
fn the_lists_are_bounded() {
    let many: Vec<RawHelper> = (0..MAX_HELPERS + 7)
        .map(|n| helper(&format!("h{n}")))
        .collect();
    let mut feed = read_all(many);
    feed.serve = Read::Ready(RawServe {
        features: (0..MAX_ITEMS + 5).map(|n| format!("f{n}")).collect(),
        ..serve()
    });
    let mut s = SettingsState::new();
    s.adopt(&feed);
    assert_eq!(s.helper_list().len(), MAX_HELPERS);
    assert_eq!(s.helpers_cut(), 7);
    let shell = ShellState::new();
    let features = s.cards(Group::Advanced, super::tests::around(&shell))[0].rows[3]
        .cell
        .words()
        .unwrap()
        .to_owned();
    assert!(features.ends_with("and 5 more"), "{features}");
    let mut wide = helper("wide");
    wide.session_allow = (0..MAX_ITEMS + 3).map(|n| format!("tool{n}")).collect();
    let detail = state(vec![wide]).helper_detail().unwrap();
    let may = detail.cards.last().unwrap();
    assert_eq!(may.bullets.len(), MAX_ITEMS + 1);
    assert_eq!(may.bullets.last().map(String::as_str), Some("and 3 more"));
    // Patterns the app already left out are counted into the same words.
    let mut cut = helper("cut");
    cut.session_allow = (0..MAX_ITEMS).map(|n| format!("tool{n}")).collect();
    cut.allow_left_out = 7;
    let detail = state(vec![cut]).helper_detail().unwrap();
    let may = detail.cards.last().unwrap();
    assert_eq!(may.bullets.last().map(String::as_str), Some("and 7 more"));
    let mut both = helper("both");
    both.session_allow = (0..MAX_ITEMS + 3).map(|n| format!("tool{n}")).collect();
    both.allow_left_out = 7;
    let detail = state(vec![both]).helper_detail().unwrap();
    let may = detail.cards.last().unwrap();
    assert_eq!(may.bullets.last().map(String::as_str), Some("and 10 more"));
}

/// Every text that comes from the serve, hostile, through every group and the
/// helper list: nothing hidden or reordering reaches a word the pages draw,
/// and nothing is longer than its cap.
#[test]
fn hostile_text_from_the_serve_is_clean_and_cut_everywhere() {
    let evil = |s: &str| format!("{s}\u{202E}\n\t\u{200B}\u{1b}[31m\u{2028}x");
    let long = "z".repeat(600);
    let hostile = RawHelper {
        name: evil("na"),
        persona: Some(evil("persona")),
        persona_chars: None,
        models: vec![
            (evil("standard"), evil("model")),
            ("advisor".to_owned(), long.clone()),
            ("default".to_owned(), evil("standard")),
        ],
        memory_room: Some(evil("room")),
        may_use: vec![],
        session_allow: vec![evil("allow"), long.clone()],
        allow_left_out: 0,
        error: None,
    };
    let broken = RawHelper {
        name: long.clone(),
        error: Some(evil(&long)),
        ..RawHelper::default()
    };
    let mut feed = read_all(vec![hostile, broken]);
    feed.serve = Read::Ready(RawServe {
        version: evil("1.0"),
        protocol_version: 1,
        scope: Some(evil("full")),
        features: vec![evil("feature"), long.clone()],
    });
    feed.models = Read::Ready(RawModels {
        models: vec![evil("m")],
        default: Some(evil("default-model")),
    });
    let mut s = SettingsState::new();
    s.adopt(&feed);
    let shell = ShellState::new();
    for pick in 0..2 {
        s.pick_helper(pick);
        for word in all_words(&s, &shell) {
            assert!(
                !word.chars().any(is_hidden_char),
                "hidden character in {word:?}"
            );
            assert!(
                word.chars().count() <= 800,
                "{} chars",
                word.chars().count()
            );
        }
    }
    assert!(s.helper_list()[0].name.chars().count() <= MAX_NAME_CHARS);
    assert!(s.helper_list()[1].name.chars().count() <= MAX_NAME_CHARS);
    assert_eq!(
        s.helper_list()[1].error.as_ref().unwrap().chars().count(),
        160
    );
}

#[test]
fn a_credential_anywhere_a_value_comes_from_the_serve_is_never_drawn() {
    let key = "sk-live-abcdefghijklmnop1234";
    let mut h = helper("leaky");
    h.persona = Some(format!("Use {key} for the call"));
    h.memory_room = Some(key.to_owned());
    h.models = vec![
        ("standard".to_owned(), key.to_owned()),
        ("api_key".to_owned(), "plain-looking".to_owned()),
        ("default".to_owned(), "standard".to_owned()),
    ];
    h.session_allow = vec![key.to_owned(), "token=abc123".to_owned()];
    let mut feed = read_all(vec![h]);
    feed.models = Read::Ready(RawModels {
        models: vec![],
        default: Some(key.to_owned()),
    });
    let mut s = SettingsState::new();
    s.adopt(&feed);
    let shell = ShellState::new();
    let words = all_words(&s, &shell);
    for word in &words {
        assert!(!word.contains("abcdefghijklmnop"), "{word}");
        assert!(!word.contains("plain-looking"), "{word}");
        assert!(!word.contains("abc123"), "{word}");
    }
    assert!(words.iter().any(|w| w == "Set (hidden)"));
}

#[test]
fn a_name_with_nothing_printable_left_is_called_unnamed_and_keeps_a_mark() {
    let s = state(vec![RawHelper {
        name: "\u{200B}\n".to_owned(),
        ..helper("x")
    }]);
    let entry = &s.helper_entries()[0];
    assert_eq!(entry.name, "Unnamed helper");
    assert_eq!(entry.initial, "?");
}

/// Every serve-given string goes through the same redaction: a credential in
/// an error, a name, a tier label, a version or a feature is drawn as hidden.
#[test]
fn a_credential_in_any_text_the_serve_gave_is_hidden_wherever_it_is_drawn() {
    let key = "`sk-abcdefghijklmnop`";
    let mut raw = helper(key);
    raw.models.push((key.to_owned(), "gpt-4o".to_owned()));
    let broken = RawHelper {
        name: "old".to_owned(),
        error: Some(format!("cannot read {key} from the file")),
        ..RawHelper::default()
    };
    let mut feed = read_all(vec![raw, broken]);
    feed.serve = Read::Ready(RawServe {
        version: key.to_owned(),
        features: vec![key.to_owned()],
        ..serve()
    });
    let mut s = SettingsState::new();
    s.adopt(&feed);
    s.pick_helper(1);
    let shell = ShellState::new();
    for g in Group::ALL {
        for w in super::tests::card_words(&s.cards(g, super::tests::around(&shell))) {
            assert!(!w.contains("abcdefghijklmnop"), "{g:?}: {w}");
        }
    }
    s.pick_helper(0);
    for w in all_words(&s, &shell) {
        assert!(!w.contains("abcdefghijklmnop"), "{w}");
    }
    let picked = s.helper_list()[0].clone();
    assert_eq!(picked.name, "Set (hidden)");
    assert_eq!(picked.initial, "?");
    s.pick_helper(1);
    let card = &s.helper_detail().unwrap().cards[0];
    assert_eq!(card.lead.as_deref(), Some("Set (hidden)"));
    assert!(s.helper_list()[0]
        .tiers
        .iter()
        .all(|(label, _)| label != key));
}

#[test]
fn rows_the_host_left_out_are_counted_as_more() {
    let mut feed = read_all((0..MAX_HELPERS).map(|n| helper(&format!("h{n}"))).collect());
    feed.helpers_left_out = 30;
    let mut s = SettingsState::new();
    s.adopt(&feed);
    assert_eq!(s.helper_list().len(), MAX_HELPERS);
    assert_eq!(s.helpers_cut(), 30);
    feed.helpers_left_out = 0;
    s.adopt(&feed);
    assert_eq!(s.helpers_cut(), 0);
}
