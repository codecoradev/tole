//! The one list of characters a reader does not see, for the redaction of known
//! secrets (`secrets`) and for the hidden-text checks (`skill_draft`).

/// A character that draws nothing or only a blank, so it can sit inside a value
/// or a word without a reader noticing: Unicode's `Default_Ignorable_Code_Point`
/// (soft hyphen, combining grapheme joiner, zero-width and bidi characters,
/// fillers, variation selectors, tags, the reserved ranges), the interlinear
/// annotation marks and the braille blank. Control characters and the line and
/// paragraph separators are not in it: they are visible as a break.
pub fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFFB}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

/// Whether `text` holds one. ASCII text, the common case, is not decoded.
pub fn has_invisible(text: &str) -> bool {
    !text.is_ascii() && text.chars().any(is_invisible)
}
