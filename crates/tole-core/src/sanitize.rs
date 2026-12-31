//! Crate-internal text sanitizer for approval surfaces (#286, #327).
//!
//! Model- or server-controlled strings reach human-facing approval
//! prompts (the `what:` line, the ACP permission title, the serve
//! queue). A raw ESC, CR, bidi override or line separator in them can
//! rewrite or visually reorder the prompt and make it say something
//! other than what will execute.

/// True for characters that must never reach an approval surface raw:
/// C0 controls (incl. ESC, CR, LF, TAB), DEL, C1 controls, line/paragraph
/// separators, bidi marks/overrides/isolates and zero-width invisibles
/// (incl. the Arabic letter mark, the Mongolian vowel separator, the word
/// joiner and the invisible math operators — scan 2026-10-28), the soft hyphen,
/// the Hangul fillers, the braille blank and the tag block (#1041).
pub(crate) fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{E0000}'..='\u{E007F}'
        )
}

/// Make `s` safe for a single-line approval prompt.
///
/// Policy: every unsafe character (see `is_unsafe`) is replaced by a
/// VISIBLE escape `\u{HEX}` (lowercase hex, no padding, e.g. ESC becomes
/// `\u{1b}`, CR `\u{d}`, RLO `\u{202e}`), so a reviewer can see that
/// something was there. The output contains no control or invisible
/// characters; everything else (spaces, quotes, letters of any script,
/// emoji) is passed through unchanged. Does NOT truncate. Idempotent.
pub(crate) fn sanitize_one_line(s: &str) -> String {
    if !s.chars().any(is_unsafe) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        if is_unsafe(c) {
            out.push_str(&format!("\\u{{{:x}}}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/unit/sanitize_tests.rs"]
mod tests;
