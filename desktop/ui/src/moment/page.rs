//! A moment as the whole page (board S1): the mark, the title, the lines, the
//! checklist of setup steps and the one next step, centred in the content
//! region. It stands in the place of the page the section would draw, because
//! while Tole is not there that page has nothing true to show.
//!
//! The AI service key has no form here and no "Check my key" button, on
//! purpose: the serve has no route for keys (config and secrets are the
//! owner's file, docs/faces.md) and the window cannot read whether one is
//! saved. The checklist says so in the model's words ("Unknown").

use rune::{col, El, ScrollSpec};
use tole_desktop_model::tokens::size;
use tole_desktop_model::MomentView;

use super::{keys, parts};
use crate::build::Build;
use crate::model::Host;

/// The page of `view`.
pub fn page<S: Host>(m: &Build, view: &MomentView) -> El {
    let press = m.moment_press();
    col()
        .key(keys::PAGE)
        .role("region")
        .label(view.label())
        .w_full()
        .h_full()
        .items_center()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .max_w(size::PAGE_MAX_WIDTH)
                .px(size::PADDING)
                .py(size::PADDING * 2.0)
                .gap(size::PADDING)
                .items_center()
                .child(parts::mark(
                    view.glyph,
                    view.tone,
                    size::ROW_HEIGHT + size::GUTTER,
                ))
                .child(parts::title(view, true, parts::page_title()))
                .children(parts::lines(view, true))
                .children(parts::steps(view))
                .children(parts::next::<S>(m, view, press, true)),
        )
}
