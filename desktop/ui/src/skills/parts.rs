//! The small pieces the page is made of: a line, a caption, a tag, a card, a
//! group heading, the failure and the note of a partial read. Colours and
//! lengths are the model's tokens, the words come from the caller (the string
//! table or the model's cleaned fields); nothing here decides what to show.
//!
//! Where an element carries its words as its label or description, the
//! drawn text is hidden from the accessibility tree, so a reader hears each
//! thing once.

use rune::{col, el, row, text, El};
use tole_desktop_model::tokens::{size, Tone};

use crate::tokens;

/// A line of text under a name: muted, wraps.
pub fn line(words: impl Into<String>) -> El {
    text(words)
        .font(tokens::body())
        .color(tokens::color(tokens::palette().text_muted))
        .min_w(0.0)
}

/// Small faint text for details and hints.
pub fn caption(words: impl Into<String>) -> El {
    text(words)
        .font(tokens::caption())
        .color(tokens::color(tokens::palette().text_faint))
        .min_w(0.0)
}

/// A technical detail (a hash, a command, a state sentence): mono and faint.
pub fn mono(words: impl Into<String>) -> El {
    text(words)
        .font(tokens::caption().mono())
        .color(tokens::color(tokens::palette().text_faint))
        .min_w(0.0)
}

/// A line of small text in the colour of `tone`: a warning on a card.
pub fn small(words: impl Into<String>, tone: Tone) -> El {
    text(words)
        .font(tokens::caption())
        .color(tokens::tone(tone))
        .min_w(0.0)
}

/// A small label with a border in the colour of `tone`. Decoration for the
/// tree: the card's description says the same words.
pub fn tag(label: &str, tone: Tone) -> El {
    let ink = tokens::tone(tone);
    el().a11y_hidden()
        .h(size::TAG_HEIGHT)
        .px(size::GUTTER)
        .radius(size::TAG_HEIGHT)
        .border(size::HAIRLINE, ink)
        .center()
        .child(
            text(label)
                .font(tokens::caption())
                .color(ink)
                .nowrap()
                .a11y_hidden(),
        )
}

/// The first line of a card: the name, and the tag (or the trust) at the
/// right. The name is the card's label, so its text is hidden from the tree.
pub fn title_row(name: &str, end: El) -> El {
    row()
        .w_full()
        .items_center()
        .gap(size::GUTTER)
        .child(
            text(name)
                .font(tokens::body())
                .color(tokens::color(tokens::palette().text_primary))
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .child(end)
}

/// A card of a list. `ask` draws it with the border of "needs the owner"
/// (amber): a draft written after reading outside text, a tool that changed.
/// `label` is the name, `description` what its state is, so a reader hears
/// both before the lines inside.
pub fn card(key: String, ask: bool, label: &str, description: &str, rows: Vec<El>) -> El {
    let p = tokens::palette();
    col()
        .key(key)
        .role("listitem")
        .label(label)
        .description(description)
        .w_full()
        .gap(size::ROW_GAP)
        .px(size::CARD_PADDING)
        .py(size::CARD_PADDING)
        .radius(size::RADIUS)
        .border(
            size::HAIRLINE,
            tokens::color(if ask { p.amber } else { p.line }),
        )
        .fill(tokens::color(p.panel))
        .children(rows)
}

/// A group heading: a caption in the colour of `tone`.
pub fn heading(key: String, words: &str, tone: Tone) -> El {
    text(words)
        .key(key)
        .role("heading")
        .level(3)
        .font(tokens::caption())
        .color(tokens::tone(tone))
        .pt(size::GUTTER)
}

/// A list of cards under `label`.
pub fn list(key: String, label: &str, cards: Vec<El>) -> El {
    col()
        .key(key)
        .role("list")
        .label(label)
        .w_full()
        .gap(size::GUTTER)
        .children(cards)
}

/// What a tab says instead of rows: not read yet, reading, nothing waiting.
pub fn plain(words: &str) -> El {
    text(words)
        .key(super::keys::NOTE)
        .role("status")
        .font(tokens::body())
        .color(tokens::color(tokens::palette().text_faint))
        .py(size::PADDING)
}

/// The last load failed: say so in the colour of a refusal, with the server's
/// words (cleaned by the model). No rows are drawn with it.
pub fn failure(what: &str, why: &str) -> El {
    let p = tokens::palette();
    col()
        .key(super::keys::FAILED)
        .role("alert")
        .label(what)
        .description(why)
        .w_full()
        .gap(size::ROW_GAP)
        .px(size::CARD_PADDING)
        .py(size::CARD_PADDING)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.danger))
        .child(
            text(what)
                .font(tokens::body())
                .color(tokens::color(p.danger))
                .a11y_hidden(),
        )
        .child(line(why).a11y_hidden())
}

/// The server could read only part of the answer: the notes it gave, under a
/// warning that the list below may be missing something. `None` when it read
/// everything.
pub fn partial(warning: &str, notes: &[String]) -> Option<El> {
    if notes.is_empty() {
        return None;
    }
    let p = tokens::palette();
    Some(
        col()
            .key(super::keys::PARTIAL)
            .role("group")
            .label(warning)
            .w_full()
            .gap(size::ROW_GAP)
            .px(size::CARD_PADDING)
            .py(size::CARD_PADDING)
            .radius(size::RADIUS)
            .border(size::HAIRLINE, tokens::color(p.amber))
            .child(
                text(warning)
                    .font(tokens::body())
                    .color(tokens::color(p.amber))
                    .a11y_hidden(),
            )
            .children(notes.iter().map(|n| line(n.clone()))),
    )
}
