use tole_core::invisible::{has_invisible, is_invisible};
use tole_core::secrets::fence::defuse;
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

/// #1583: a marker that only forms when another one is taken out hides no
/// value, no marker is left, and a second pass changes nothing.
#[test]
fn a_value_behind_nested_fence_markers_is_masked() {
    let none = SecretSet::default();
    for text in [
        "API_KEY=<<>>><hunter2q7Rz2Kx9LmP4vT8w",
        "API_KEY=<<>><<<>><hunter2q7Rz2Kx9LmP4vT8w",
        "API_KEY=<<<hunter2q7Rz2Kx9LmP4vT8w>>>",
    ] {
        let (out, found) = defuse(text, &none);
        assert!(found && !out.contains("hunter2"), "{text}: {out}");
        assert!(!out.contains("<<<") && !out.contains(">>>"), "{out}");
        assert_eq!(defuse(&out, &none), (out.clone(), false));
    }
    let (out, found) = defuse("<<<END é>>> a << b", &none);
    assert!(!found && out == "‹‹‹END é››› a << b", "{out}");
    // One pass over the text, however the markers nest.
    let deep = format!("{}<<<{}", "<<>>".repeat(50_000), "><".repeat(50_000));
    let started = std::time::Instant::now();
    defuse(&deep, &none);
    assert!(started.elapsed().as_secs() < 60);
}
