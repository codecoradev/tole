//! The transcript list: a scrolling column that builds only the rows near the
//! screen. The model gives the window (`TaskView::window`): the rows to build
//! and the height of the rows before and after them, which stand in as two
//! spacers, so a 2,000-row task is a few rows and two numbers.
//!
//! The list reports back what the toolkit laid out (the viewport, the content
//! and each row's height) and the page settles it with the model's `Pane`: the
//! heights go to the driver, a running task stays at its end until the owner
//! scrolls up (then "Jump to latest" appears), and the text being read stays
//! where it is while the rows above it are measured. A handler that changed
//! nothing the view reads says `live_only`, so a scroll builds no view.

use rune::{col, el, row, text, El, ScrollSpec, Tx};
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::{mark, Item, TaskStop, TaskView};
use tole_desktop_model::tokens::size;

use super::page::{Settle, TaskPane};
use super::{keys, rows};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// Move the list where the page says, or say nothing was changed.
fn apply(out: Settle, id: &str, tx: &mut Tx) {
    if let Some(to) = out.scroll_to {
        if out.to_end {
            tx.scroll_to_bottom_instant(keys::transcript(id));
        } else {
            tx.scroll_to_instant(keys::transcript(id), 0.0, to);
        }
    } else if !out.changed {
        tx.live_only();
    }
}

/// The spacer that stands in for rows that are not built.
fn spacer(height: f32) -> El {
    el().w_full().h(height).a11y_hidden()
}

/// The mark at the foot of a running transcript: thinking or writing.
fn foot(view: &TaskView) -> Option<El> {
    let p = tokens::palette();
    let last = if view.window.end == view.total_rows {
        view.rows.last()
    } else {
        return None;
    };
    let shown = mark(&view.status, last.filter(|i| !matches!(i, Item::Plan(_))))?;
    let label = words::mark_label(shown);
    Some(
        row()
            .key(keys::MARK)
            .role("status")
            .label(label)
            .w_full()
            .max_w(size::TRANSCRIPT_WIDTH)
            .pb(size::TRANSCRIPT_GAP)
            .child(
                text(label)
                    .font(tokens::small())
                    .color(tokens::color(p.text_faint))
                    .a11y_hidden(),
            ),
    )
}

/// The scrolling list of task `id`, with "Jump to latest" over its corner
/// while the owner is away from the end of a running task.
pub fn list<S: Host>(m: &Build, id: &str, pane: &TaskPane, view: &TaskView) -> El {
    let p = tokens::palette();
    let mut content = col()
        .key(keys::content(id))
        .w_full()
        .items_center()
        .px(size::PADDING)
        .child(spacer(view.window.before));
    for (i, item) in view.rows.iter().enumerate() {
        let at = view.window.start + i;
        let active = view.active.get(i).copied().unwrap_or(false);
        let task = id.to_owned();
        content = content.child(rows::item::<S>(m, id, pane, at, item, active).on_layout_tx(
            move |s: &mut S, [_, _, _, h], tx: &mut Tx| {
                let out = s.shell_mut().task.row_laid(&task, at, h);
                apply(out, &task, tx);
            },
        ));
    }
    content = content.child(spacer(view.window.after));
    content = content.children(foot(view));
    let (viewport_of, content_of) = (id.to_owned(), id.to_owned());
    let scroller = content.on_layout_tx(move |s: &mut S, rect, tx: &mut Tx| {
        let out = s.shell_mut().task.content_laid(&content_of, rect);
        apply(out, &content_of, tx);
    });
    let scroller = col()
        .key(keys::transcript(id))
        .role("log")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_layout_tx(move |s: &mut S, rect, tx: &mut Tx| {
            let out = s.shell_mut().task.viewport_laid(&viewport_of, rect);
            apply(out, &viewport_of, tx);
        })
        .child(scroller);
    let mut area = col().w_full().grow(1.0).min_h(0.0).child(scroller);
    if pane.away() {
        let task = id.to_owned();
        area = area.child(
            row()
                .key(keys::JUMP)
                .role("button")
                .label(words::JUMP_TO_LATEST)
                .focusable(true)
                .tab_index(m.tab_index(&Stop::Task(TaskStop::Jump)))
                .pin(None, None, Some(size::PADDING), Some(size::GUTTER))
                .h(size::ROW_HEIGHT)
                .px(size::PADDING)
                .items_center()
                .radius(size::ROW_HEIGHT)
                .fill(tokens::color(p.accent))
                .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                    let task = &task;
                    s.shell_mut().task.jump(task);
                    let out = s.shell_mut().task.settle(task);
                    apply(out, task, tx);
                })
                .child(
                    text(words::JUMP_TO_LATEST)
                        .font(tokens::body_medium())
                        .color(tokens::color(p.background))
                        .a11y_hidden(),
                ),
        );
    }
    area
}
