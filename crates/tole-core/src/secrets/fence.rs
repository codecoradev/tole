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

/// `text` without its runs of three or more `<` or `>`, also those that only
/// form once a run between them is gone. One pass.
fn without_markers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().map(Some).chain([None]) {
        let last = out.chars().last().filter(|l| matches!(l, '<' | '>'));
        if let Some(last) = last.filter(|l| c != Some(*l)) {
            let kept = out.trim_end_matches(last).len();
            if out.len() - kept >= 3 {
                out.truncate(kept);
            }
        }
        out.extend(c);
    }
    out
}
