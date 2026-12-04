//! The approval card: what Tole wants to do, in plain words, and the two
//! answers (boards S4 and S5).
//!
//! A reusable component: [`card`] draws one [`ApprovalCard`] of the model for
//! any host state `S`, so the Approvals page and the task view show the same
//! card. It decides nothing: the words, the care level and whether it can be
//! answered are the model's. A card that cannot be answered has no buttons and
//! says why; the buttons that exist are the model's [`BUTTONS`], in its order,
//! and a press carries the id of THIS card. There is no "always allow".
//!
//! Every string drawn here is a field of the card, which the model made safe
//! to draw (hidden and reordering characters become visible escapes, long text
//! keeps its head and its tail around a marker); a target with no space to
//! break at wraps anywhere.

use rune::{col, row, text, El};
use tole_desktop_model::approvals::{
    strings, ApprovalCard, Button, CardState, PageStop, BUTTONS,
};
use tole_desktop_model::tokens::{font, size};

use super::parts::{button, care_colours, labelled, note, outcome_colours, pill, wrapped, Look};
use super::{keys, preview};
use crate::model::Host;
use crate::tokens;

/// Draws `card`. `details_open` is the host's state of the technical details;
/// `tab_index` gives each of the card's controls its place in the host's Tab
/// order (the model's `page_stops`). The technical details sit below the
/// answers: opening them never pushes the buttons away, and the last Tab stop
/// is never an answer.
pub fn card<S: Host>(c: &ApprovalCard, details_open: bool, tab_index: &dyn Fn(PageStop) -> i32) -> El {
    let preview = (!c.preview.lines.is_empty()).then(|| preview::block(&c.preview));
    col()
        .key(keys::card(&c.id))
        .role("region")
        .label(c.title.clone())
        .w_full()
        .gap(size::PADDING)
        .child(head(c))
        .children(c.warning.map(note))
        .children(preview)
        .children(c.preview_note.map(preview_note))
        .child(facts(c))
        .child(footer::<S>(c, tab_index))
        .child(toggle::<S>(c, details_open, tab_index))
        .children(details_open.then(|| details(c)))
}

/// The origin of a helper's request, the title, the subject and the pill. The
/// effect is a sentence, sometimes a long one: it goes under the title instead
/// of squeezing it.
fn head(c: &ApprovalCard) -> El {
    let p = tokens::palette();
    let (ink, fill) = match c.state {
        CardState::Decided(outcome) => outcome_colours(outcome),
        _ => care_colours(c.care),
    };
    let pill_text = match c.state {
        CardState::Decided(outcome) => strings::outcome_label(outcome),
        _ => c.effect_line,
    };
    let subject_style = if c.wording.is_file() {
        tokens::body()
    } else {
        tokens::body().mono()
    };
    col()
        .w_full()
        .gap(size::ROW_GAP)
        .children(
            c.origin
                .clone()
                .map(|o| wrapped(o, tokens::caption(), p.text_muted)),
        )
        .child(
            text(c.title.clone())
                .role("heading")
                .level(3)
                .font(card_title())
                .color(tokens::color(p.text_primary))
                .wrap(),
        )
        .child(wrapped(c.subject.clone(), subject_style, p.text_muted))
        .child(pill(pill_text, ink, fill).mt(size::GUTTER))
}

/// The title of a card: the medium weight at the model's card title size.
fn card_title() -> rune::TextStyle {
    rune::TextStyle::new(font::CARD_TITLE, tokens::MEDIUM)
}

fn preview_note(words: &'static str) -> El {
    wrapped(words, tokens::caption(), tokens::palette().text_faint)
}

/// "Where", "Waits" and "Also told".
fn facts(c: &ApprovalCard) -> El {
    let p = tokens::palette();
    let ink = if c.outside_folder {
        p.danger
    } else {
        p.text_primary
    };
    let mut rows = vec![labelled(
        strings::LABEL_WHERE,
        wrapped(c.where_line, tokens::body(), ink),
    )];
    if let Some(left) = &c.waits_line {
        rows.push(labelled(
            strings::LABEL_WAITS,
            wrapped(left.clone(), tokens::body(), p.text_primary),
        ));
    }
    for told in &c.also_told {
        rows.push(labelled(
            strings::LABEL_ALSO_TOLD,
            wrapped(told.clone(), tokens::body(), p.text_primary),
        ));
    }
    col().w_full().gap(size::GUTTER).children(rows)
}

/// The technical details: the model's rows, in the monospace font.
fn details(c: &ApprovalCard) -> El {
    let p = tokens::palette();
    col()
        .w_full()
        .gap(size::GUTTER)
        .children(c.details.iter().map(|d| {
            labelled(
                d.label,
                wrapped(d.value.clone(), tokens::body().mono(), p.text_primary),
            )
        }))
}

fn toggle<S: Host>(c: &ApprovalCard, open: bool, tab_index: &dyn Fn(PageStop) -> i32) -> El {
    let p = tokens::palette();
    let id = c.id.clone();
    let words = if open {
        strings::HIDE_DETAILS
    } else {
        strings::SHOW_DETAILS
    };
    rune::el()
        .key(keys::details(&c.id))
        .role("button")
        .label(words)
        .expanded(open)
        .focusable(true)
        .tab_index(tab_index(PageStop::Details))
        .self_start()
        .px(size::GUTTER)
        .py(size::ROW_GAP)
        .radius(size::RADIUS)
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().toggle_approval_details(&id))
        .child(
            text(words)
                .font(tokens::body())
                .color(tokens::color(p.accent))
                .nowrap()
                .a11y_hidden(),
        )
}

/// The fine print and the answers; or, for a card that cannot be answered, why.
fn footer<S: Host>(c: &ApprovalCard, tab_index: &dyn Fn(PageStop) -> i32) -> El {
    let p = tokens::palette();
    let fine = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(size::ROW_GAP)
        .children(
            c.notes
                .iter()
                .map(|n| wrapped(*n, tokens::caption(), p.text_faint)),
        );
    let right = if c.answerable() {
        row()
            .gap(size::GUTTER)
            .children(BUTTONS.iter().map(|b| answer::<S>(c, *b, tab_index)))
    } else {
        let ink = match c.state {
            CardState::Answering(_) => p.text_muted,
            _ => p.amber,
        };
        let mut state = col()
            .max_w(size::CONTENT_MAX_WIDTH / 2.0)
            .role("status");
        if let Some(words) = c.state_note {
            state = state.child(wrapped(words, tokens::body(), ink));
        }
        state
    };
    row()
        .w_full()
        .gap(size::PADDING)
        .items_center()
        .child(fine)
        .child(right)
}

/// One answer. The press asks the model to send it; the model refuses a card
/// that is not waiting, so pressing twice sends once.
fn answer<S: Host>(c: &ApprovalCard, b: Button, tab_index: &dyn Fn(PageStop) -> i32) -> El {
    let id = c.id.clone();
    let decision = b.decision();
    let look = match b {
        Button::AllowOnce => Look::Primary,
        Button::DontAllow => Look::Plain,
    };
    button::<S>(
        keys::answer(&c.id, b),
        strings::button_label(b),
        look,
        tab_index(PageStop::of_button(b)),
        move |s: &mut S| s.shell_mut().answer_approval(&id, decision),
    )
}
