use super::*;

#[test]
fn escapes_each_unsafe_class_visibly() {
    for (raw, want) in [
        ("\x1b", "\\u{1b}"),
        ("\r", "\\u{d}"),
        ("\n", "\\u{a}"),
        ("\t", "\\u{9}"),
        ("\0", "\\u{0}"),
        ("\x7f", "\\u{7f}"),
        ("\u{80}", "\\u{80}"),
        ("\u{9f}", "\\u{9f}"),
        ("\u{202A}", "\\u{202a}"),
        ("\u{202E}", "\\u{202e}"),
        ("\u{2066}", "\\u{2066}"),
        ("\u{2069}", "\\u{2069}"),
        ("\u{200E}", "\\u{200e}"),
        ("\u{200F}", "\\u{200f}"),
        ("\u{2028}", "\\u{2028}"),
        ("\u{2029}", "\\u{2029}"),
        ("\u{200B}", "\\u{200b}"),
        ("\u{200C}", "\\u{200c}"),
        ("\u{200D}", "\\u{200d}"),
        ("\u{FEFF}", "\\u{feff}"),
        ("\u{061C}", "\\u{61c}"),
        ("\u{180E}", "\\u{180e}"),
        ("\u{2060}", "\\u{2060}"),
        ("\u{2064}", "\\u{2064}"),
        ("\u{206A}", "\\u{206a}"),
        ("\u{206F}", "\\u{206f}"),
    ] {
        assert_eq!(sanitize_one_line(&format!("a{raw}b")), format!("a{want}b"));
    }
}

#[test]
fn ansi_sequence_loses_its_escape() {
    let out = sanitize_one_line("x\x1b[2Ky");
    assert_eq!(out, "x\\u{1b}[2Ky");
    assert!(!out.chars().any(|c| c.is_control()));
}

#[test]
fn benign_text_is_unchanged() {
    let s = "write file \"a b/é.txt\" 日本語 🚀 it's ok";
    assert_eq!(sanitize_one_line(s), s);
}

#[test]
fn idempotent_and_does_not_truncate() {
    let long = format!("{}\x1b", "a".repeat(5000));
    let once = sanitize_one_line(&long);
    assert_eq!(sanitize_one_line(&once), once);
    assert!(once.len() > 5000);
}
