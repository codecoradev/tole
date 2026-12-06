//! One row of the transcript: the owner's words as a bubble, Tole's answer as
//! Markdown, a "Working" group, a plan, and Tole's own note to the model.
//! Every row is a column that holds the gap under it, so the height the toolkit
//! reports for it is the height the model's list adds up.

use rune::{col, el, row, text, El};
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::{ink, owner_words, plan_look, Item};
use tole_desktop_model::tokens::{font, size};

use super::page::TaskPane;
use super::{keys, prose, work};
use crate::build::Build;
use crate::model::Host;
use crate::tokens;

/// The owner's words as a bubble at the right; a note sent to a running turn
/// says so above it. The words are cleaned (`owner_words`), the lines stay.
fn user(row_at: usize, said: &str, images: u32, steer: bool) -> El {
    let p = tokens::palette();
    let (clean, _) = owner_words(said);
    let mut bubble = col()
        .max_w(size::TRANSCRIPT_WIDTH * 0.85)
        .px(size::BUBBLE_PAD_X)
        .py(size::BUBBLE_PAD_Y)
        .gap(size::ROW_GAP * 2.0)
        .radius(size::BUBBLE_RADIUS)
        .fill(tokens::color(p.raised));
    if steer {
        bubble = bubble.child(
            text(words::STEER_LABEL)
                .font(tokens::caption())
                .color(tokens::color(p.text_faint)),
        );
    }
    bubble = bubble.child(
        text(clean)
            .key(keys::words(row_at))
            .font(tokens::body().lh(font::BODY * font::LINE))
            .color(tokens::color(p.text_primary))
            .wrap()
            .min_w(0.0)
            .selectable(true),
    );
    if images > 0 {
        bubble = bubble.child(
            text(words::images_label(images))
                .font(tokens::small())
                .color(tokens::color(p.text_faint)),
        );
    }
    row().w_full().justify_end().child(bubble)
}

/// Tole's own note to the model (a refused call, a stop gate): not the owner's
/// words and not an answer, so it is labelled and quiet.
fn note(row_at: usize, said: &str) -> El {
    let p = tokens::palette();
    col()
        .w_full()
        .gap(size::ROW_GAP * 2.0)
        .child(
            text(words::NOTE_LABEL)
                .font(tokens::caption())
                .color(tokens::color(p.text_faint)),
        )
        .child(
            text(said.to_owned())
                .key(keys::words(row_at))
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .wrap()
                .min_w(0.0),
        )
}

/// A plan: a caption and each item with its dot and how far it is.
fn plan(items: &[tole_desktop_model::task::PlanItem]) -> El {
    let p = tokens::palette();
    let list = col()
        .w_full()
        .gap(size::ROW_GAP * 2.0)
        .children(items.iter().map(|item| {
            let look = plan_look(item.status);
            row()
                .w_full()
                .gap(size::GUTTER)
                .items_center()
                .child(
                    el().a11y_hidden()
                        .size(size::STEP_DOT, size::STEP_DOT)
                        .radius(size::STEP_DOT)
                        .fill(tokens::color(ink(&p, look.dot))),
                )
                .child(
                    text(item.text.clone())
                        .font(tokens::body())
                        .color(tokens::color(p.text_primary))
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    text(words::plan_mark(item.status))
                        .font(tokens::small())
                        .color(tokens::color(ink(&p, look.state)))
                        .nowrap(),
                )
        }));
    col()
        .w_full()
        .gap(size::GUTTER)
        .child(
            text(words::PLAN_CAPTION)
                .font(tokens::caption())
                .color(tokens::color(p.text_faint)),
        )
        .child(list)
}

/// The row at transcript position `row_at`, `active` for a "Working" group that
/// is going on. It holds the gap under it, and is keyed by its position.
pub fn item<S: Host>(
    m: &Build,
    id: &str,
    pane: &TaskPane,
    row_at: usize,
    item: &Item,
    active: bool,
) -> El {
    let body = match item {
        Item::User {
            text,
            images,
            steer,
        } => user(row_at, text, *images, *steer),
        Item::Note(said) => note(row_at, said),
        Item::Answer { markdown, cut, .. } => prose::answer(markdown, *cut),
        Item::Work(group) => work::group::<S>(m, id, pane, row_at, group, active),
        Item::Plan(items) => plan(items),
    };
    col()
        .key(keys::row(row_at))
        .w_full()
        .max_w(size::TRANSCRIPT_WIDTH)
        .pb(size::TRANSCRIPT_GAP)
        .child(body)
}
