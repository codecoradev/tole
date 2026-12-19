//! The small pieces the page is made of: a status line, a caption, a section
//! label, a button that cannot be pressed and a choice chip. Colours and
//! lengths are the model's tokens, the words come from the caller (the string
//! table or the model's cleaned fields); nothing here decides what to show.
//!
//! Where an element carries its words as its label, the drawn text is hidden
//! from the accessibility tree, so a reader hears each thing once.

use rune::{col, el, text, El, TextStyle};
use tole_desktop_model::tokens::{font, size, tint, Rgb};

use crate::tokens;

/// A line that stands where content would be, or says how far it can be
/// trusted: a `status`, so a reader hears it when the answer comes. The
/// server's own reason, cleaned by the model, goes under it as its description.
pub fn status_line(key: &str, words: &str, why: Option<&str>) -> El {
    let mut line = col()
        .key(key.to_owned())
        .role("status")
        .label(words.to_owned())
        .w_full()
        .gap(size::ROW_GAP)
        .py(size::GUTTER)
        .child(
            text(words.to_owned())
                .font(tokens::body())
                .color(tokens::color(tokens::palette().text_faint))
                .wrap()
                .min_w(0.0)
                .a11y_hidden(),
        );
    if let Some(why) = why {
        line = line.description(why.to_owned()).child(
            text(why.to_owned())
                .font(tokens::small())
                .color(tokens::color(tokens::palette().text_faint))
                .wrap_anywhere()
                .min_w(0.0)
                .a11y_hidden(),
        );
    }
    line
}

/// A wrapped line of `style` and `ink`; text from outside breaks anywhere when
/// it has no space to break at.
pub fn words(words: impl Into<String>, style: TextStyle, ink: Rgb) -> El {
    text(words)
        .font(style)
        .color(tokens::color(ink))
        .wrap_anywhere()
        .min_w(0.0)
}

/// Small faint text for hints and details.
pub fn caption(words_of: impl Into<String>) -> El {
    words(words_of, tokens::caption(), tokens::palette().text_faint)
}

/// The label of a part of a form or a report.
pub fn label(words_of: &str) -> El {
    words(
        words_of.to_owned(),
        tokens::body_medium(),
        tokens::palette().text_primary,
    )
}

/// A heading of a pane.
pub fn heading(words_of: &str, level: u32) -> El {
    text(words_of.to_owned())
        .role("heading")
        .level(level)
        .font(TextStyle::new(
            if level <= 2 {
                font::CARD_TITLE
            } else {
                font::HEADING
            },
            tokens::MEDIUM,
        ))
        .color(tokens::color(tokens::palette().text_primary))
        .wrap()
        .min_w(0.0)
}

/// A button that cannot be pressed now: a quiet label, no Tab stop.
pub fn disabled_button(key: &str, label_of: &'static str) -> El {
    let p = tokens::palette();
    el().key(key.to_owned())
        .role("button")
        .label(label_of)
        .disabled(true)
        .h(size::ROW_HEIGHT)
        .px(size::PADDING)
        .radius(size::RADIUS)
        .center()
        .fill(tokens::color(p.raised))
        .child(
            text(label_of)
                .font(tokens::body_medium())
                .color(tokens::color(p.text_faint))
                .nowrap()
                .a11y_hidden(),
        )
}

/// A choice that can be on or off: a helper (`checkbox`) or one of a set
/// (`radio`). It is a Tab stop at `index`; `press` is the whole of what it
/// does. Disabled, it is a quiet label with no stop.
pub struct Choice<'a> {
    pub key: String,
    pub role: &'static str,
    pub name: String,
    pub detail: Option<&'a str>,
    pub on: bool,
    pub index: i32,
    pub enabled: bool,
}

pub fn choice<S: 'static>(c: Choice<'_>, press: impl Fn(&mut S) + 'static) -> El {
    let p = tokens::palette();
    let mut chip = col()
        .key(c.key)
        .role(c.role)
        .label(c.name.clone())
        .checked(c.on)
        .min_w(0.0)
        .max_w(size::CONTENT_MAX_WIDTH)
        .gap(size::ROW_GAP)
        .px(size::GUTTER)
        .py(size::GUTTER)
        .radius(size::RADIUS)
        .border(
            size::HAIRLINE,
            tokens::color(if c.on { p.accent } else { p.line }),
        )
        .fill(if c.on {
            tokens::color(tint::ADDED)
        } else {
            rune::Color::TRANSPARENT
        })
        .child(
            words(
                c.name,
                tokens::body_medium(),
                if c.enabled {
                    p.text_primary
                } else {
                    p.text_faint
                },
            )
            .a11y_hidden(),
        );
    if let Some(detail) = c.detail {
        chip = chip
            .description(detail.to_owned())
            .child(words(detail.to_owned(), tokens::small(), p.text_muted).a11y_hidden());
    }
    if c.enabled {
        chip.focusable(true)
            .press_on_return()
            .tab_index(c.index)
            .hover_fill(tokens::color(p.raised))
            .on_press(press)
    } else {
        chip.disabled(true)
    }
}
