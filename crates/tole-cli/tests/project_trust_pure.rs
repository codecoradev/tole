#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use tole_cli::config::project_trust::*;

#[test]
fn is_yes_accepts_only_y_and_yes() {
    for y in ["y", "Y", "yes", "YES", " Yes \n"] {
        assert!(is_yes(y), "{y:?}");
    }
    for n in ["", "\n", "n", "no", "yep", "yes please", "ye"] {
        assert!(!is_yes(n), "{n:?}");
    }
}

#[test]
fn sanitize_policy() {
    assert_eq!(sanitize("a\nb c"), "a\nb c");
    assert_eq!(sanitize("a\tb"), "a\\tb");
    assert_eq!(sanitize("\x1b[2J"), "\\u{1b}[2J");
    assert_eq!(sanitize("x\ry"), "x\\u{d}y");
    assert_eq!(sanitize("\u{202e}"), "\\u{202e}");
    assert_eq!(sanitize("\u{2028}"), "\\u{2028}");
    assert_eq!(sanitize("a\0b"), "a\\u{0}b");
    assert_eq!(sanitize("héllo ✓"), "héllo ✓");
}

#[test]
fn diff_small_cases() {
    assert_eq!(line_diff("a\nb\nc", "a\nB\nc"), "  a\n- b\n+ B\n  c");
    assert_eq!(line_diff("a\nb", "a\nb\nc"), "  a\n  b\n+ c");
    assert_eq!(line_diff("a\nb\nc", "a\nc"), "  a\n- b\n  c");
    let far = line_diff("1\n2\n3\n4\n5\n6\n7\nx", "1\n2\n3\n4\n5\n6\n7\ny");
    assert!(far.starts_with("  ...\n"), "{far}");
    assert!(far.ends_with("- x\n+ y"), "{far}");
    // CRLF-only change is visible, not invisible.
    let crlf = line_diff("a\nb", "a\r\nb");
    assert!(crlf.contains("+ a\\u{d}"), "{crlf}");
}

#[test]
fn diff_over_limit_falls_back_to_summary() {
    let old = "x\n".repeat(MAX_DIFF_LINES + 5);
    let new = "y\n".repeat(10);
    let d = line_diff(&old, &new);
    assert_eq!(
        d,
        format!("changed ({} lines -> {} lines)", MAX_DIFF_LINES + 6, 11)
    );
}
