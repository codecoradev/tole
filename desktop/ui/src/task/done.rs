//! The Done moment of a task (board S12, "All done"): a card between the
//! transcript and the composer that says, in plain words, what Tole saved,
//! edited or deleted, with the folder to open and the technical details behind
//! "Show technical details".
//!
//! Every rule and word is the model's (`TaskDone`, `strings::done`): when it is
//! there, what it says, whether it may say the work is safe, and the file
//! lines. This draws them and binds the two presses (the details switch, which
//! is the window's own, and "Open the folder", which asks the host through
//! `ShellModel::open_task_folder`). The names, folders and paths were made
//! printable and cut when the model took them and are never in a key: rows are
//! keyed by their place.

use rune::{col, el, row, text, El, ScrollSpec};
use tole_desktop_model::strings::done as words;
use tole_desktop_model::task::{DoneFile, PanelTab, TaskDone, TaskStop};
use tole_desktop_model::tokens::{size, Tone};
use tole_desktop_model::Glyph;

use super::keys;
use super::page::TaskPane;
use crate::approvals::parts::{button, labelled, wrapped, Look};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::moment::parts::mark;
use crate::tokens;

/// One file: its name and what was done to it, and where.
fn file(at: usize, f: &DoneFile) -> El {
    let p = tokens::palette();
    col()
        .key(keys::done_file(at))
        .role("listitem")
        .label(f.label())
        .w_full()
        .gap(size::ROW_GAP)
        .px(size::CARD_PADDING)
        .py(size::GUTTER)
        .border_sides([0.0, 0.0, size::HAIRLINE, 0.0], tokens::color(p.line))
        .child(
            text(f.name.clone())
                .font(tokens::body_medium())
                .color(tokens::color(p.text_primary))
                .wrap_anywhere()
                .a11y_hidden(),
        )
        .child(
            text(f.line())
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .wrap_anywhere()
                .a11y_hidden(),
        )
}

/// The files, bordered like the checklist of a moment, and the count of the
/// ones not listed.
fn files(d: &TaskDone) -> Vec<El> {
    if d.files.is_empty() {
        return Vec::new();
    }
    let p = tokens::palette();
    let mut out = vec![col()
        .key(keys::DONE_FILES)
        .role("list")
        .label(PanelTab::Files.label())
        .w_full()
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .fill(tokens::color(p.background))
        .children(d.files.iter().enumerate().map(|(at, f)| file(at, f)))];
    if d.more > 0 {
        let said = tole_desktop_model::strings::panel::more_files_text(d.more);
        out.push(
            wrapped(said.clone(), tokens::small(), p.text_faint)
                .key(keys::DONE_MORE)
                .role("status")
                .label(said),
        );
    }
    out
}

/// The safe line (green, only where the model says it is known) and the notes
/// (amber, what the window cannot vouch for).
fn assurance(d: &TaskDone) -> Vec<El> {
    let p = tokens::palette();
    let mut out = Vec::new();
    if let Some(safe) = d.safe {
        out.push(
            wrapped(safe, tokens::body_medium(), p.ok)
                .key(keys::DONE_SAFE)
                .role("status")
                .label(safe),
        );
    }
    out.extend(d.notes.iter().enumerate().map(|(at, note)| {
        wrapped(note.clone(), tokens::small(), p.amber)
            .key(keys::done_note(at))
            .role("status")
            .label(note.clone())
    }));
    out
}

/// "Show technical details" and "Hide technical details".
fn toggle<S: Host>(m: &Build, id: &str, open: bool) -> El {
    let p = tokens::palette();
    let task = id.to_owned();
    let said = if open {
        words::HIDE_DETAILS
    } else {
        words::SHOW_DETAILS
    };
    el().key(keys::DONE_DETAILS)
        .role("button")
        .label(said)
        .expanded(open)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Task(TaskStop::DoneDetails)))
        .self_start()
        .px(size::GUTTER)
        .py(size::ROW_GAP)
        .radius(size::RADIUS)
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().task.toggle_done_details(&task))
        .child(
            text(said)
                .font(tokens::body())
                .color(tokens::color(p.accent))
                .nowrap()
                .a11y_hidden(),
        )
}

/// The technical details: the steps and the full paths, in the monospace font.
fn details(d: &TaskDone) -> El {
    let p = tokens::palette();
    col()
        .key(keys::DONE_DETAIL_LIST)
        .w_full()
        .gap(size::GUTTER)
        .children(d.details.iter().enumerate().map(|(at, x)| {
            labelled(
                x.label,
                wrapped(x.value.clone(), tokens::body().mono(), p.text_primary),
            )
            .key(keys::done_detail(at))
        }))
}

/// "Open the folder", pressed for task `id`: a Tab stop at `stop`'s place.
pub fn open_folder<S: Host>(m: &Build, id: &str, key: &'static str, stop: TaskStop) -> El {
    let task = id.to_owned();
    button::<S>(
        key.to_owned(),
        words::OPEN_FOLDER,
        Look::Accent,
        m.tab_index(&Stop::Task(stop)),
        move |s: &mut S| s.shell_mut().open_task_folder(&task),
    )
}

/// The card of the finished task `id`, drawn in a panel that scrolls inside
/// itself when it is taller than [`size::TASK_CARD_MAX_HEIGHT`].
fn card<S: Host>(m: &Build, id: &str, pane: &TaskPane, d: &TaskDone) -> El {
    let p = tokens::palette();
    let ink = match d.tone() {
        Tone::Attention => p.amber,
        _ => p.line,
    };
    let head = row()
        .w_full()
        .gap(size::GUTTER)
        .items_center()
        .child(mark(Glyph::Done, d.tone(), size::ROW_HEIGHT))
        .child(
            text(words::TITLE)
                .key(keys::DONE_TITLE)
                .role("heading")
                .level(3)
                .font(tokens::card_title())
                .color(tokens::color(p.text_primary))
                .wrap_anywhere(),
        );
    let mut body = col()
        .w_full()
        .gap(size::PADDING)
        .child(head)
        .child(
            wrapped(d.summary.clone(), tokens::body(), p.text_primary)
                .key(keys::DONE_SUMMARY)
                .a11y_hidden(),
        )
        .children(assurance(d))
        .children(files(d));
    let folder = m.task_folder(id).is_some();
    let mut actions = row().w_full().gap(size::GUTTER).items_center();
    if folder {
        actions = actions.child(open_folder::<S>(
            m,
            id,
            keys::DONE_OPEN,
            TaskStop::DoneOpenFolder,
        ));
    }
    if d.has_details() {
        actions = actions.child(toggle::<S>(m, id, pane.done.details_open));
    }
    body = body.child(actions);
    if let Some(note) = pane.done.folder_note().filter(|_| folder) {
        body = body.child(
            wrapped(note, tokens::small(), p.amber)
                .key(keys::DONE_FOLDER_NOTE)
                .role("alert")
                .label(note),
        );
    }
    if pane.done.details_open && d.has_details() {
        body = body.child(details(d));
    }
    col()
        .key(keys::DONE_CARD)
        .role("region")
        .label(d.label())
        .w_full()
        .max_w(size::TRANSCRIPT_WIDTH)
        .max_h(size::TASK_CARD_MAX_HEIGHT)
        .radius(size::BUBBLE_RADIUS)
        .border(size::HAIRLINE, tokens::color(ink))
        .fill(tokens::color(p.panel))
        .child(
            col()
                .w_full()
                .padding(size::BUBBLE_PAD_X)
                .scroll(ScrollSpec::default())
                .child(body),
        )
}

/// The Done card area of task `id`, or `None` while the task is not over.
pub fn block<S: Host>(m: &Build, id: &str, pane: &TaskPane) -> Option<El> {
    let d = TaskDone::of(&pane.view, &pane.panel)?;
    Some(
        col()
            .key(keys::DONE_AREA)
            .w_full()
            .px(size::PADDING)
            .pb(size::GUTTER)
            .items_center()
            .child(card::<S>(m, id, pane, &d)),
    )
}
