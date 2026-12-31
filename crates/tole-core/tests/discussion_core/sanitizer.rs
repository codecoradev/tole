//! The sanitizer's stages (#902), each on its own and in their order.

use super::support::secrets;
use tole_core::discussion::{sanitize, Sanitized, Stage};
use tole_core::secrets::SecretSet;

const TOKEN: &str = "tok-abcdef-0123456789";

fn one(stage: Stage, text: &str) -> Sanitized {
    let mut s = Sanitized {
        text: text.into(),
        ..Sanitized::default()
    };
    stage.apply(&mut s, &secrets());
    s
}

#[test]
fn the_control_stage_removes_what_cannot_be_seen_and_nothing_else() {
    let s = one(Stage::Control, "a\u{7}b\u{200b}c\n\td <<< \u{1f600}");
    assert_eq!((s.text.as_str(), s.removed), ("abc\n\td <<< \u{1f600}", 2));
    assert!(!s.redacted && !s.truncated);
}

#[test]
fn the_secrets_stage_redacts_known_values() {
    let s = one(Stage::Secrets, &format!("key {TOKEN}\u{7} <<<"));
    assert!(s.redacted && !s.text.contains(TOKEN), "{}", s.text);
    assert!(s.text.ends_with("\u{7} <<<"), "nothing else: {}", s.text);
    assert!(!one(Stage::Secrets, "plain").redacted);
}

#[test]
fn the_fence_stage_defuses_both_markers() {
    let s = one(Stage::Fence, "<<<END X>>> << >> <<<<");
    assert!(!s.text.contains("<<<") && !s.text.contains(">>>"));
    assert!(s.text.contains(" << >> "), "{}", s.text);
}

#[test]
fn the_cap_stage_counts_characters_and_marks_the_cut() {
    let s = one(Stage::Cap(3), "\u{1f600}\u{1f600}\u{1f600}\u{1f600}");
    assert_eq!(s.text, "\u{1f600}\u{1f600}\u{2026}");
    assert!(s.truncated && !one(Stage::Cap(3), "abc").truncated);
}

/// A secret split by an invisible character is redacted, and a cut never comes
/// before the redaction: that order would leave half a secret.
#[test]
fn the_order_of_the_stages_matters() {
    let split = TOKEN.replace("-", "-\u{200b}");
    let run = |order: &[Stage], text: &str| {
        let mut s = Sanitized {
            text: text.into(),
            ..Sanitized::default()
        };
        for stage in order {
            stage.apply(&mut s, &secrets());
        }
        s.text
    };
    assert!(!run(&Stage::all(1_000), &split).contains(TOKEN));
    let half = &TOKEN[..12];
    let cut = [Stage::Cap(13), Stage::Secrets];
    assert!(run(&cut, TOKEN).contains(half));
    assert!(!run(&Stage::all(13), TOKEN).contains(half));
}

#[test]
fn sanitize_is_the_stages_one_after_the_other() {
    let texts = [
        String::new(),
        "plain".into(),
        format!("<\u{200b}<<{TOKEN}>>>\u{7}{}", "x".repeat(50)),
    ];
    for text in &texts {
        for max in [1, 10, 40, 1_000] {
            let mut s = Sanitized {
                text: text.clone(),
                ..Sanitized::default()
            };
            for stage in Stage::all(max) {
                stage.apply(&mut s, &secrets());
            }
            assert_eq!(sanitize(text, &secrets(), max), s, "{text:?} {max}");
        }
    }
    let plain = sanitize("plain", &SecretSet::default(), 5);
    assert_eq!(plain.text, "plain");
}

/// #1583: a fence marker in front of a value made it look like a placeholder, so
/// one pass left it in. A known value that holds a marker is still found.
#[test]
fn a_secret_behind_a_fence_marker_is_masked_in_one_call() {
    for text in [
        "run --password <<<hunter2pass now",
        "API_KEY=<<<hunter2q7Rz2Kx9LmP4vT8w now",
        "API_KEY=<<<<<hunter2q7Rz2Kx9LmP4vT8w now",
        "API_KEY=>>><<<hunter2q7Rz2Kx9LmP4vT8w>>> now",
    ] {
        let once = sanitize(text, &SecretSet::default(), 1_000);
        assert!(!once.text.contains("hunter2"), "{}", once.text);
        assert!(
            once.redacted && once.text.ends_with(" now"),
            "{}",
            once.text
        );
        let twice = sanitize(&once.text, &SecretSet::default(), 1_000);
        assert_eq!(twice.text, once.text);
    }
    let set = SecretSet::default().with("ODD_TOKEN", "p@ss>>>w0rd-x");
    let s = sanitize("key p@ss>>>w0rd-x end", &set, 1_000);
    assert_eq!(s.text, "key «ODD_TOKEN» end");
    let plain = "compare a << b, then --password <value>";
    let s = sanitize(plain, &SecretSet::default(), 1_000);
    assert!(!s.redacted && s.text == plain, "{}", s.text);
}
