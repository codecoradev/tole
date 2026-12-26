use tole_core::invisible::{has_invisible, is_invisible};
use tole_core::secrets::SecretSet;
use tole_core::skill_draft::is_hidden;

/// #1586: one list for the redaction and the hidden-text check.
#[test]
fn every_invisible_character_is_redacted_through_and_counts_as_hidden() {
    let set = SecretSet::default().with("MY_TOKEN", "tok-abcdef-0123456789");
    let missed = [
        '\u{34F}',
        '\u{17B4}',
        '\u{17B5}',
        '\u{180B}',
        '\u{180C}',
        '\u{180D}',
        '\u{180F}',
        '\u{1D173}',
        '\u{1D17A}',
        '\u{FFF9}',
        '\u{FFFA}',
        '\u{FFFB}',
    ];
    for c in missed {
        assert!(is_invisible(c) && is_hidden(c), "U+{:04X}", c as u32);
        let text = format!("x tok-abc{c}def-0123456789 y");
        assert!(has_invisible(&text));
        assert_eq!(set.redact(&text), "x «MY_TOKEN» y", "U+{:04X}", c as u32);
    }
}

#[test]
fn text_a_reader_sees_is_not_invisible() {
    for c in "aZ0 -_é\u{301}中한ក្ខא\u{5B0}\u{1f600}\n\t\u{1b}\u{2028}\u{a0}".chars() {
        assert!(!is_invisible(c), "U+{:04X}", c as u32);
    }
}
