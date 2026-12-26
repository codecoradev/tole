//! Untrusted text for a fenced field: secrets redacted, `<<<` and `>>>` broken
//! up so the text cannot close the fence.

use super::SecretSet;

/// `text` with its secrets redacted and its fence markers neutralized, and
/// whether a secret was found.
///
/// The two get in each other's way: a known value may hold a marker, and a
/// marker in front of a value makes it look like a placeholder (`<value>`) or,
/// neutralized, like prose. So secrets are looked for in the text as it is, in
/// the text without its markers (when that finds one, the markers are left
/// out), and in the result (#1583).
pub fn defuse(text: &str, secrets: &SecretSet) -> (String, bool) {
    let first = secrets.redact(text).into_owned();
    let mut found = first != text;
    if !first.contains("<<<") && !first.contains(">>>") {
        return (first, found);
    }
    let bare = without_markers(&first);
    let red = secrets.redact(&bare);
    let open = if red == bare {
        first
    } else {
        found = true;
        red.into_owned()
    };
    let shown = open
        .replace("<<<", "\u{2039}\u{2039}\u{2039}")
        .replace(">>>", "\u{203a}\u{203a}\u{203a}");
    let last = secrets.redact(&shown).into_owned();
    found |= last != shown;
    (last, found)
}

/// `text` without its runs of three or more `<` or `>`.
fn without_markers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let run = if matches!(c, '<' | '>') {
            rest.len() - rest.trim_start_matches(c).len()
        } else {
            c.len_utf8()
        };
        if run < 3 || !matches!(c, '<' | '>') {
            out.push_str(&rest[..run]);
        }
        rest = &rest[run..];
    }
    out
}
