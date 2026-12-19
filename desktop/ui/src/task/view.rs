//! The page of a task (board S3): the strip, the transcript and the composer.
//!
//! A task whose history is still being read, or that has no words yet, says so
//! in the model's words instead of showing an empty list; the strip and the
//! composer are there from the start, so the owner can close the tab or write
//! the first message.

use rune::{col, row, text, El};
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::mark;
use tole_desktop_model::tokens::size;

use super::{approval, compose, done, keys, list, panel, strip};
use crate::build::Build;
use crate::model::Host;
use crate::tokens;

/// The page of task `id`, which the model says is shown.
pub fn page<S: Host>(m: &Build, id: &str) -> El {
    let p = tokens::palette();
    let Some(pane) = m.task.pane(id) else {
        return col().w_full().h_full();
    };
    let view = &pane.view;
    let working = mark(&view.status, view.rows.last()).is_some();
    let body = if view.total_rows == 0 && !working {
        let line = if view.resume.is_resuming() {
            words::RESUMING_BODY
        } else if view.loading {
            words::LOADING
        } else {
            words::EMPTY_TASK
        };
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .px(size::PADDING)
            .child(
                text(line)
                    .key(keys::EMPTY)
                    .role("status")
                    .font(tokens::body())
                    .color(tokens::color(p.text_muted))
                    .max_w(size::TRANSCRIPT_WIDTH)
                    .wrap(),
            )
    } else {
        list::list::<S>(m, id, pane, view)
    };
    let transcript = col()
        .key(keys::page(id))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(strip::strip::<S>(m, id, view))
        .child(body)
        .children(approval::block::<S>(m, id, view))
        .children(done::block::<S>(m, id, pane))
        .child(compose::composer::<S>(m, id, pane, view));
    row()
        .w_full()
        .h_full()
        .child(transcript)
        .child(panel::panel::<S>(m, id, pane))
}
