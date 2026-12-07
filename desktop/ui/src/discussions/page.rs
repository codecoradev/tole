//! The Discussions page (board S15): the list on the left and, on the right,
//! the new-discussion form, the report of the picked discussion, or what to do
//! when neither is open. A pure function of `ShellModel::discussions`.

use rune::{col, row, text, El, ScrollSpec};
use tole_desktop_model::discussions::Pane;
use tole_desktop_model::strings::discussions as words;
use tole_desktop_model::tokens::size;

use super::parts::words as wrapped;
use super::{form, keys, list, report};
use crate::build::Build;
use crate::model::Host;
use crate::tokens;

/// The body of the section while Discussions is the section.
pub fn page<S: Host>(m: &Build) -> El {
    col().key(keys::PAGE).w_full().h_full().child(
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(list::pane::<S>(m))
            .child(detail::<S>(m)),
    )
}

/// The right of the page.
fn detail<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let body = match &m.discussions.page.pane {
        Pane::Empty => col()
            .key(keys::PANE_EMPTY)
            .w_full()
            .max_w(size::CONTENT_MAX_WIDTH)
            .padding(size::PADDING)
            .gap(size::GUTTER)
            .child(wrapped(words::SUBTITLE, tokens::body(), p.text_muted))
            .child(
                text(words::PANE_EMPTY)
                    .font(tokens::body())
                    .color(tokens::color(p.text_faint))
                    .wrap()
                    .min_w(0.0),
            ),
        Pane::New => form::form::<S>(m),
        Pane::Report(_) => report::report::<S>(m),
    };
    col()
        .key(keys::PANE)
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .scroll(ScrollSpec::default())
        .child(body)
}
