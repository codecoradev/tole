//! One task row of the list.

use rune::{col, el, row, text, El};
use tole_desktop_model::task_strings::NEW_TASK_TAB;
use tole_desktop_model::tokens::size;
use tole_desktop_model::{strings, SidebarStop, StatusFilter, TaskRow};

use crate::focus::{self, Stop};
use crate::model::{Host, ShellModel};
use crate::{keys, tokens};

/// The words of a row, in the order a reader hears them: the title (the
/// model has no word for an untitled task but the one a new task's tab shows),
/// the kind, where the task is, when, new replies, and the preview.
pub fn words(task: &TaskRow, now_ms: u64) -> Vec<String> {
    let mut out = vec![task
        .title
        .clone()
        .unwrap_or_else(|| NEW_TASK_TAB.to_owned())];
    out.push(strings::sidebar_row_chip(task.kind()).to_owned());
    out.extend(status(task).map(str::to_owned));
    out.extend(task.time_text(now_ms));
    out.extend(strings::sidebar_replies_text(task.replies()));
    out.extend(task.preview.clone());
    out
}

/// Where the task is, in the model's own filter words: the chip of the first
/// status filter that matches the row's phase (a phase none of them names,
/// such as an offline task, has no chip).
fn status(task: &TaskRow) -> Option<&'static str> {
    StatusFilter::ALL
        .into_iter()
        .find(|f| f.matches(task.phase()))
        .map(strings::status_filter_label)
}

/// A row: a button whose name is one sentence, so a reader says one line per
/// task. Pressing it asks the app to open the task.
pub fn view<S: Host>(m: &ShellModel, task: &TaskRow) -> El {
    let p = tokens::palette();
    let id = task.id.clone();
    let name = words(task, m.now_ms).join(", ");
    let ink = tokens::tone(task.tone());
    let title = task
        .title
        .clone()
        .unwrap_or_else(|| NEW_TASK_TAB.to_owned());
    let mut first = row().w_full().gap(size::GUTTER).items_center().child(
        text(title)
            .font(tokens::body_medium())
            .color(tokens::color(p.text_primary))
            .grow(1.0)
            .min_w(0.0)
            .truncate()
            .a11y_hidden(),
    );
    if let Some(time) = task.time_text(m.now_ms) {
        first = first.child(
            text(time)
                .font(tokens::caption())
                .color(tokens::color(p.text_faint))
                .nowrap()
                .a11y_hidden(),
        );
    }
    let mut second = row().w_full().gap(size::GUTTER).items_center().child(
        el().size(size::DOT, size::DOT)
            .radius(size::DOT)
            .fill(ink)
            .a11y_hidden(),
    );
    if let Some(word) = status(task) {
        second = second.child(
            text(word)
                .font(tokens::small())
                .color(ink)
                .nowrap()
                .a11y_hidden(),
        );
    }
    second = second.child(
        text(strings::sidebar_row_chip(task.kind()))
            .font(tokens::small())
            .color(tokens::color(p.text_muted))
            .nowrap()
            .a11y_hidden(),
    );
    if let Some(replies) = strings::sidebar_replies_text(task.replies()) {
        second = second.child(
            text(replies)
                .font(tokens::small())
                .color(tokens::color(p.amber))
                .nowrap()
                .a11y_hidden(),
        );
    }
    if let Some(preview) = &task.preview {
        second = second.child(
            text(preview.clone())
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        );
    }
    let press_id = id.clone();
    col()
        .key(keys::row(&id))
        .role("button")
        .label(name)
        .focusable(true)
        .tab_index(focus::tab_index(m, &Stop::Sidebar(SidebarStop::Row(id))))
        .w_full()
        .h(size::LIST_ROW_HEIGHT)
        .px(size::GUTTER)
        .gap(size::ROW_GAP)
        .justify_center()
        .radius(size::RADIUS)
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().request_open(&press_id))
        .child(first)
        .child(second)
}
