//! Small pieces shared by the list pages (Automations, Skills and tools).

/// Where a page's data is: nothing asked yet, asked, shown, or the last ask
/// failed (with the words to show).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Load {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed(String),
}

/// Characters that hide or reorder text, or draw as nothing: bidirectional
/// marks, overrides and isolates, zero-width characters, the invisible
/// operators and formatting marks, the soft hyphen, the filler characters, the
/// blank braille cell, the byte order mark and the tag characters. The set
/// tole-core's `sanitize::is_unsafe` escapes, less the control characters and
/// the line and paragraph separators, which the callers turn into spaces or
/// line breaks (this crate cannot depend on tole-core, so a test spells the
/// same set out).
fn hidden(c: char) -> bool {
    matches!(
        c,
        '\u{AD}'
            | '\u{061C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

/// `true` for a character no text drawn for the owner may hold: a control
/// character, a line or paragraph separator, or one [`printable`] drops. A
/// test oracle for "nothing hidden reached the screen".
pub fn is_hidden_char(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') || hidden(c)
}

/// Long model text (an answer, in Markdown) made safe to draw without losing
/// its structure: what [`printable`] drops is dropped, the line and paragraph
/// separators and other line breaks stay as `\n` (`\r` is dropped, so `\r\n`
/// is one break), tabs stay, other control characters become spaces. It works
/// character by character, so a text cut into pieces cleans the same.
pub(crate) fn clean_text(s: &str) -> String {
    s.chars()
        .filter(|c| !hidden(*c) && *c != '\r')
        .map(|c| match c {
            '\u{2028}' | '\u{2029}' => '\n',
            '\n' | '\t' => c,
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

/// [`clean_text`] cut to `max` characters (the last one an ellipsis when cut).
/// The flag says whether it was cut.
pub(crate) fn printable_text(s: &str, max: usize) -> (String, bool) {
    let clean = clean_text(s);
    if clean.chars().count() <= max {
        return (clean, false);
    }
    let mut cut: String = clean.chars().take(max.saturating_sub(1)).collect();
    cut.push('\u{2026}');
    (cut, true)
}

/// Text that came from a file, a model or a server, made safe to draw: control
/// characters (newlines, tabs, escapes) and the line and paragraph separators
/// become spaces; bidirectional marks and overrides and zero-width characters
/// are dropped; the ends are trimmed and it is cut to `max` characters (an
/// ellipsis marks a cut). Nothing a model wrote is shown raw. Public so that an
/// adapter that must hand a server's words to a page outside the model's own
/// text (an error message) cleans them the same way.
pub fn printable(s: &str, max: usize) -> String {
    let flat: String = s
        .chars()
        .filter(|c| !hidden(*c))
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let flat = flat.trim();
    if flat.chars().count() <= max {
        return flat.to_owned();
    }
    let mut cut: String = flat.chars().take(max.saturating_sub(1)).collect();
    cut.push('\u{2026}');
    cut
}

/// The longest piece of text from outside (a serve's last words, a path, a
/// version) that a serve line carries.
const MAX_OUTSIDE_CHARS: usize = 160;

/// [`printable`] at the length a serve line gives to words from outside.
pub(crate) fn outside(text: &str) -> String {
    printable(text, MAX_OUTSIDE_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_and_overrides_never_reach_the_screen() {
        assert_eq!(printable("a\nb\t\u{1b}[31mc", 40), "a b  [31mc");
        assert_eq!(printable("x\u{202E}evil", 40), "xevil");
        assert_eq!(printable("  padded  ", 40), "padded");
    }

    #[test]
    fn marks_that_hide_or_reorder_text_are_dropped_and_separators_are_spaces() {
        assert_eq!(printable("a\u{200E}b\u{200F}c\u{061C}d", 40), "abcd");
        assert_eq!(
            printable("a\u{200B}b\u{200D}c\u{2060}d\u{FEFF}e", 40),
            "abcde"
        );
        assert_eq!(
            printable("one\u{2028}two\u{2029}three", 40),
            "one two three"
        );
    }

    /// The set tole-core's `sanitize::is_unsafe` escapes, spelled out, so the
    /// two cannot drift apart unnoticed.
    #[test]
    fn every_character_tole_core_escapes_is_hidden_here_too() {
        let spelled = [
            '\u{AD}',
            '\u{61C}',
            '\u{115F}',
            '\u{1160}',
            '\u{180E}',
            '\u{2028}',
            '\u{2029}',
            '\u{2060}',
            '\u{2061}',
            '\u{2062}',
            '\u{2063}',
            '\u{2064}',
            '\u{206A}',
            '\u{206F}',
            '\u{2800}',
            '\u{3164}',
            '\u{FEFF}',
            '\u{FFA0}',
            '\u{E0000}',
            '\u{E0041}',
            '\u{E007F}',
        ];
        for c in spelled
            .into_iter()
            .chain('\u{200B}'..='\u{200F}')
            .chain('\u{202A}'..='\u{202E}')
            .chain('\u{2066}'..='\u{2069}')
        {
            assert!(is_hidden_char(c), "U+{:04X} is hidden", c as u32);
        }
        assert!(is_hidden_char('\u{1b}'));
        assert!(!is_hidden_char('a') && !is_hidden_char(' ') && !is_hidden_char('é'));
        // The edges just outside each range stay visible: the set did not widen.
        for c in [
            '\u{AC}',
            '\u{AE}',
            '\u{34F}',
            '\u{115E}',
            '\u{1161}',
            '\u{180D}',
            '\u{180F}',
            '\u{200A}',
            '\u{2027}',
            '\u{202F}',
            '\u{205F}',
            '\u{2065}',
            '\u{2070}',
            '\u{27FF}',
            '\u{2801}',
            '\u{3163}',
            '\u{3165}',
            '\u{FE0F}',
            '\u{FEFE}',
            '\u{FF00}',
            '\u{FFA1}',
            '\u{DFFFF}',
            '\u{E0080}',
        ] {
            assert!(!is_hidden_char(c), "U+{:04X} is not hidden", c as u32);
        }
        let shown = printable("a\u{AD}b\u{2061}c\u{206A}d\u{2800}e\u{E0041}f\u{3164}g", 40);
        assert_eq!(shown, "abcdefg");
        assert!(shown.chars().all(|c| !is_hidden_char(c)));
    }

    #[test]
    fn a_long_text_is_cut_with_a_mark() {
        let cut = printable(&"a".repeat(50), 10);
        assert_eq!(cut.chars().count(), 10);
        assert!(cut.ends_with('\u{2026}'));
        assert_eq!(printable("short", 10), "short");
    }

    #[test]
    fn long_text_keeps_its_lines_loses_what_hides_text_and_is_cut_at_a_character() {
        let clean = clean_text("a\r\nb\u{2028}c\td\u{202E}e\u{1b}f\u{200B}");
        assert_eq!(clean, "a\nb\nc\tde f");
        assert_eq!(printable_text("héllo", 10), ("héllo".to_string(), false));
        assert_eq!(
            printable_text("héllo wörld", 5),
            ("héll\u{2026}".to_string(), true)
        );
    }
}
