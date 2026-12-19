//! Small pieces the card and the page share: a pill, a button, a labelled row
//! and the amber bar of a warning. Colours are the model's palette and tints;
//! which one a care level or an outcome gets is the only choice made here, as
//! in the GPUI view.

use rune::{col, el, row, text, El};
use tole_desktop_model::approvals::{Care, Outcome};
use tole_desktop_model::tokens::{size, tint, Rgb};

use crate::model::Host;
use crate::tokens;

/// The ink and the fill of the pill and the title mark for a care level.
pub fn care_colours(care: Care) -> (Rgb, Rgb) {
    let p = tokens::palette();
    match care {
        Care::Notice => (p.ok, tint::ADDED),
        Care::Caution => (p.amber, tint::WARNING),
        Care::Danger => (p.danger, tint::REMOVED),
    }
}

/// The ink and the fill that say how a request ended: green for allowed,
/// amber for not allowed, grey when the time ran out or nobody knows.
pub fn outcome_colours(outcome: Outcome) -> (Rgb, Rgb) {
    let p = tokens::palette();
    match outcome {
        Outcome::Allowed => (p.ok, tint::ADDED),
        Outcome::NotAllowed => (p.amber, tint::WARNING),
        Outcome::Expired | Outcome::Closed => (p.text_muted, p.raised),
    }
}

/// A short status in a coloured pill.
pub fn pill(words: impl Into<String>, ink: Rgb, fill: Rgb) -> El {
    el().px(size::GUTTER)
        .py(size::ROW_GAP)
        .radius(size::RADIUS)
        .fill(tokens::color(fill))
        .self_start()
        .child(
            text(words)
                .font(tokens::caption())
                .color(tokens::color(ink))
                .wrap_anywhere(),
        )
}

/// A row of a card: a faint label and its value.
pub fn labelled(label: &'static str, value: El) -> El {
    let p = tokens::palette();
    row()
        .w_full()
        .gap(size::PADDING)
        .child(
            text(label)
                .font(tokens::body())
                .color(tokens::color(p.text_muted))
                .w(size::LABEL_WIDTH)
                .nowrap(),
        )
        .child(col().grow(1.0).min_w(0.0).child(value))
}

/// A line of text that wraps, anywhere when it has no space to break at (a
/// target of 1,100 characters must not run out of the card).
pub fn wrapped(words: impl Into<String>, style: rune::TextStyle, ink: Rgb) -> El {
    text(words)
        .font(style)
        .color(tokens::color(ink))
        .wrap_anywhere()
}

/// A bar that says what can not be trusted (a warning of the card, a line
/// about a list that may be incomplete).
pub fn note(words: impl Into<String>) -> El {
    let p = tokens::palette();
    col()
        .role("note")
        .w_full()
        .px(size::GUTTER)
        .py(size::GUTTER)
        .radius(size::RADIUS)
        .fill(tokens::color(tint::WARNING))
        .border(size::HAIRLINE, tokens::color(tint::WARNING_LINE))
        .child(wrapped(words, tokens::caption(), p.amber))
}

/// How a button looks: the amber one is the answer that lets Tole go on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Plain,
    Primary,
    /// The page's own go-ahead in the accent colour (a button that starts
    /// something, as opposed to the amber answer of an approval).
    Accent,
}

/// A button that is a Tab stop at `index`, named by `label`. `key` belongs to
/// the card (a press that began on one card must not finish on another).
pub fn button<S: Host>(
    key: String,
    label: &'static str,
    look: Look,
    index: i32,
    press: impl Fn(&mut S) + 'static,
) -> El {
    let p = tokens::palette();
    let (fill, line, ink) = match look {
        Look::Primary => (tokens::color(p.amber), p.amber, p.background),
        Look::Accent => (tokens::color(p.accent), p.accent, p.background),
        Look::Plain => (rune::Color::TRANSPARENT, p.line, p.text_primary),
    };
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .tab_index(index)
        .h(size::ROW_HEIGHT)
        .px(size::PADDING)
        .radius(size::RADIUS)
        .center()
        .fill(fill)
        .border(size::HAIRLINE, tokens::color(line))
        .hover_fill(match look {
            Look::Primary => tokens::color(p.amber),
            Look::Accent => tokens::color(p.accent),
            Look::Plain => tokens::color(p.raised),
        })
        .on_press(press)
        .child(
            text(label)
                .font(tokens::body_medium())
                .color(tokens::color(ink))
                .nowrap()
                .a11y_hidden(),
        )
}
