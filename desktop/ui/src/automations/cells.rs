//! The small pieces the table, the history and the notices share: a cell of
//! the table, a dot in the colour of a tone, small text, and the type of the
//! page's sub-headings.

use rune::{col, el, text, El, TextStyle};
use tole_desktop_model::tokens::{font, size, Tone};

use crate::tokens;

/// A cell of the table: of the given width, which gives way a little when the
/// row is narrower than its columns (the page is never wider than the
/// model's `PAGE_MAX_WIDTH`), or (`None`) the name's, which takes what is left
/// and never less than [`size::COL_NAME_MIN`]: a name column squeezed to
/// nothing wraps its text one letter to a line.
pub fn cell(width: Option<f32>) -> El {
    let base = col().gap(size::ROW_GAP).min_w(0.0);
    match width {
        Some(w) => base.w(w).shrink(),
        None => base.grow(1.0).min_w(size::COL_NAME_MIN).shrink(),
    }
}

/// The cell of the switch: exactly [`size::COL_ON`] wide, never squeezed.
pub fn switch_cell() -> El {
    col().w(size::COL_ON).min_w(size::COL_ON)
}

/// The dot of a tone, decoration for the tree (the words say the same).
pub fn dot(tone: Tone) -> El {
    el().a11y_hidden()
        .size(size::DOT, size::DOT)
        .radius(size::DOT)
        .fill(tokens::tone(tone))
}

/// Small text in the colour of its tone, under a name or a run. Part of its
/// parent's name, so hidden from the tree on its own when `hidden`.
pub fn small(words: impl Into<String>, tone: Tone) -> El {
    text(words)
        .font(tokens::small())
        .color(tokens::tone(tone))
        .min_w(0.0)
}

/// The type of the history's heading (`font::CARD_TITLE`).
pub fn card_title() -> TextStyle {
    TextStyle::new(font::CARD_TITLE, tokens::MEDIUM)
}

/// The type of the page's title (`font::TITLE`).
pub fn title() -> TextStyle {
    TextStyle::new(font::TITLE, tokens::MEDIUM)
}
