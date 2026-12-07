//! A moment as a card above the page (board S12): a mark, the title, the lines
//! and, if the model has one, the button. The page below keeps its last-known
//! rows, which are real and may be old; the card says so in the model's words.

use rune::{col, row, El};
use tole_desktop_model::tokens::{size, Tone};
use tole_desktop_model::{MomentView, Placement};

use super::{keys, parts};
use crate::build::Build;
use crate::model::Host;
use crate::tokens;

/// The card of the build's moment; `None` when its moment is not a card.
pub fn card<S: Host>(m: &Build) -> Option<El> {
    let view = m.moment().filter(|v| v.placement() == Placement::Card)?;
    Some(draw::<S>(m, view))
}

fn draw<S: Host>(m: &Build, view: &MomentView) -> El {
    let p = tokens::palette();
    let line = match view.tone {
        Tone::Bad => p.danger,
        Tone::Attention => p.amber,
        Tone::Good | Tone::Neutral => p.line,
    };
    let mut words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(size::ROW_GAP)
        .child(parts::title(view, false, tokens::card_title()))
        .children(parts::lines(view, false));
    if let Some(next) = parts::next::<S>(m, view, m.moment_press(), false) {
        words = words.child(next);
    }
    col().w_full().px(size::PADDING).pt(size::GUTTER).child(
        row()
            .key(keys::CARD)
            .role("status")
            .label(view.label())
            .w_full()
            .gap(size::PADDING)
            .items_start()
            .px(size::CARD_PADDING)
            .py(size::CARD_PADDING)
            .radius(size::RADIUS)
            .border(size::HAIRLINE, tokens::color(line))
            .fill(tokens::color(p.panel))
            .child(parts::mark(view.glyph, view.tone, size::ROW_HEIGHT))
            .child(words),
    )
}
