//! A card of rows, drawn as the model's [`Card`] says. The words, the values
//! and what stands in for an unknown one are the model's (`settings::view`);
//! this module only gives each a place and a colour.
//!
//! No row is a control: a setting this window cannot change is a value, and a
//! choice is the picture of what is in force. A card is a group for a reader
//! (its title is its name) and a row is a group named by its label with the
//! value as its description, so each thing is heard once; the drawn texts are
//! hidden from the tree for that reason.

use rune::{col, el, row, text, El};
use tole_desktop_model::settings::{Card, Cell, Mark, Row};
use tole_desktop_model::strings::settings as words;
use tole_desktop_model::tokens::size;

use crate::tokens;

/// The cards of a page, in a column. `key_of` and `row_key` name them.
pub fn column(
    cards: &[Card],
    key_of: impl Fn(usize) -> String,
    row_key: impl Fn(usize, usize) -> String,
) -> El {
    col().w_full().gap(size::PADDING).children(
        cards
            .iter()
            .enumerate()
            .map(|(at, c)| card(key_of(at), c, |r| row_key(at, r))),
    )
}

/// One card.
pub fn card(key: String, card: &Card, row_key: impl Fn(usize) -> String) -> El {
    let p = tokens::palette();
    let mut body = col()
        .key(key)
        .role("group")
        .w_full()
        .gap(size::GUTTER)
        .px(size::CARD_PADDING)
        .py(size::CARD_PADDING)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .fill(tokens::color(p.panel));
    if let Some(title) = &card.title {
        body = body.label(title.clone()).child(
            text(title.clone())
                .role("heading")
                .level(3)
                .font(tokens::body_medium())
                .color(tokens::color(p.text_primary))
                .min_w(0.0),
        );
    }
    if let Some(lead) = &card.lead {
        body = body.child(plain(lead));
    }
    body = body.children(
        card.rows
            .iter()
            .enumerate()
            .map(|(at, r)| line(row_key(at), r)),
    );
    if !card.bullets.is_empty() {
        body = body.child(
            col()
                .role("list")
                .w_full()
                .gap(size::ROW_GAP)
                .children(card.bullets.iter().map(|b| bullet(b))),
        );
    }
    if let Some(note) = &card.note {
        body = body.child(caption(note));
    }
    body
}

/// A line of muted text that wraps.
pub fn plain(words: &str) -> El {
    text(words.to_owned())
        .font(tokens::body())
        .color(tokens::color(tokens::palette().text_muted))
        .min_w(0.0)
}

/// Small faint text.
pub fn caption(words: &str) -> El {
    text(words.to_owned())
        .font(tokens::caption())
        .color(tokens::color(tokens::palette().text_faint))
        .min_w(0.0)
}

fn bullet(words: &str) -> El {
    let p = tokens::palette();
    row()
        .role("listitem")
        .label(words.to_owned())
        .w_full()
        .gap(size::GUTTER)
        .items_center()
        .child(
            el().a11y_hidden()
                .size(size::DOT / 2.0, size::DOT / 2.0)
                .radius(size::DOT)
                .fill(tokens::color(p.text_faint)),
        )
        .child(
            text(words.to_owned())
                .font(tokens::body())
                .color(tokens::color(p.text_secondary))
                .min_w(0.0)
                .a11y_hidden(),
        )
}

/// One row: a mark when it is a choice, the label with its tag and note, and
/// the value at the right.
fn line(key: String, r: &Row) -> El {
    let p = tokens::palette();
    let mut said = vec![r.label.clone()];
    if r.mark == Mark::On {
        said.push(words::TAG_IN_USE.to_owned());
    }
    said.extend(r.tag.clone());
    said.extend(r.cell.words().map(str::to_owned));
    let mut head = row()
        .w_full()
        .items_center()
        .gap(size::GUTTER)
        .child(
            text(r.label.clone())
                .font(tokens::body_medium())
                .color(tokens::color(p.text_primary))
                .min_w(0.0)
                .a11y_hidden(),
        )
        .children(r.tag.as_deref().map(tag));
    if r.cell != Cell::None {
        head = head.child(el().grow(1.0)).child(value(&r.cell));
    }
    let mut text_col = col().grow(1.0).min_w(0.0).gap(size::ROW_GAP).child(head);
    if let Some(note) = &r.note {
        text_col = text_col.child(caption(note).a11y_hidden());
    }
    let mut line = row()
        .key(key)
        .role("group")
        .label(said.join(", "))
        .description(r.note.clone().unwrap_or_default())
        .w_full()
        .gap(size::GUTTER)
        .items_start();
    if r.mark != Mark::None {
        line = line.child(radio(r.mark == Mark::On));
    }
    line.child(text_col)
}

/// The picture of a choice: a ring, filled when it is in force. Decoration.
fn radio(on: bool) -> El {
    let p = tokens::palette();
    let edge = if on { p.accent } else { p.text_faint };
    el().a11y_hidden()
        .size(size::ICON, size::ICON)
        .radius(size::ICON)
        .border(size::HAIRLINE * 2.0, tokens::color(edge))
        .center()
        .children(on.then(|| {
            el().a11y_hidden()
                .size(size::DOT, size::DOT)
                .radius(size::DOT)
                .fill(tokens::color(p.accent))
        }))
}

/// A small label with a border; decoration for the tree (the row's name says
/// the same words).
fn tag(label: &str) -> El {
    let p = tokens::palette();
    el().a11y_hidden()
        .h(size::TAG_HEIGHT)
        .px(size::GUTTER)
        .radius(size::TAG_HEIGHT)
        .border(size::HAIRLINE, tokens::color(p.line))
        .center()
        .child(
            text(label.to_owned())
                .font(tokens::caption())
                .color(tokens::color(p.text_muted))
                .nowrap()
                .a11y_hidden(),
        )
}

/// The value at the right of a row, in the colour of what it is: a fact, a
/// hidden credential, or something the window does not have.
fn value(cell: &Cell) -> El {
    let p = tokens::palette();
    let (ink, mono) = match cell {
        Cell::Text(_) => (p.text_secondary, false),
        Cell::Hidden => (p.text_muted, false),
        Cell::Unknown(_) | Cell::Unavailable(_) | Cell::None => (p.text_faint, false),
    };
    let words = cell.words().unwrap_or_default().to_owned();
    let t = text(words)
        .font(if mono {
            tokens::body().mono()
        } else {
            tokens::body()
        })
        .color(tokens::color(ink))
        .min_w(0.0)
        .a11y_hidden();
    row().max_w(size::LIST_WIDTH).justify_end().child(t)
}
