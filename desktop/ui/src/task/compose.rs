//! The composer under the transcript: a box that grows with its text, the keys
//! it takes, and the send button.
//!
//! Every rule is the model's (`Composer::enter`, `SendMode`, `Outbox`): Enter
//! sends and Shift+Enter breaks the line (Rune's text field handles Shift+Enter
//! itself and calls the submit only for a plain Enter), an Enter that belongs to
//! an input method is left to it, a note written while a turn runs is a note and
//! not a new prompt, and the words come back into the box when the send was
//! refused. The owner's own words are never cleaned in the box (they are theirs);
//! they are cleaned where they are drawn.

use rune::{auto_grow, col, edit_access, el, row, text, text_input, El, Tx};
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::{Resume, SendMode, TaskStop, TaskView, COMPOSER_LINES};
use tole_desktop_model::tokens::{font, size};

use super::attach;
use super::keys;
use super::page::TaskPane;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The note above the box: why a past task cannot be continued (the serve would
/// not make it live), a send that may or may not have arrived, or one the task
/// refused (the words are back in the box).
fn note(view: &TaskView, refused: bool) -> Option<El> {
    let p = tokens::palette();
    let (said, ink) = if let Resume::Failed(problem) = view.resume {
        (words::resume_problem(problem), p.danger)
    } else if view.last_send_uncertain {
        (words::SEND_UNCERTAIN, p.amber)
    } else if refused {
        (words::SEND_REFUSED, p.danger)
    } else {
        return None;
    };
    Some(
        text(said)
            .key(keys::COMPOSER_NOTE)
            .role("status")
            .font(tokens::small())
            .color(tokens::color(ink))
            .wrap()
            .min_w(0.0),
    )
}

/// The send button: pressable while the words could be sent, a quiet label
/// otherwise (and then not a stop).
fn send<S: Host>(m: &Build, id: &str, mode: SendMode, can_send: bool) -> El {
    let p = tokens::palette();
    let label = words::send_label(mode);
    let button = el()
        .key(keys::send(id))
        .role("button")
        .label(label)
        .h(size::ROW_HEIGHT)
        .px(size::PADDING)
        .items_center()
        .radius(size::RADIUS);
    let words_of = |ink| {
        text(label)
            .font(tokens::body_medium())
            .color(tokens::color(ink))
            .a11y_hidden()
    };
    if can_send {
        let task = id.to_owned();
        button
            .focusable(true)
            .tab_index(m.tab_index(&Stop::Task(TaskStop::Send)))
            .fill(tokens::color(p.accent))
            .on_press(move |s: &mut S| {
                s.shell_mut().task.enter(&task, false);
            })
            .child(words_of(p.background))
    } else {
        button
            .disabled(true)
            .fill(tokens::color(p.raised))
            .child(words_of(p.text_faint))
    }
}

/// The composer of task `id`.
pub fn composer<S: Host>(m: &Build, id: &str, pane: &TaskPane, view: &TaskView) -> El {
    let p = tokens::palette();
    let mode = view.status.send;
    let can_send = pane.can_send();
    let hint = words::composer_hint(view);
    let (edit, submit) = (id.to_owned(), id.to_owned());
    let input = text_input(&pane.composer, tokens::body().lh(font::BODY * font::LINE))
        .key(keys::composer_input(id))
        .label(hint)
        .placeholder(hint, tokens::color(p.text_faint))
        .color(tokens::color(p.text_primary))
        .tab_index(m.tab_index(&Stop::Task(TaskStop::Composer)))
        .on_edit(edit_access(move |s: &mut S| {
            s.shell_mut().task.composer_mut(&edit)
        }))
        .on_submit(move |s: &mut S, _: &mut Tx| {
            s.shell_mut().task.enter(&submit, false);
        })
        .w_full();
    let keys_hint = if matches!(mode, SendMode::Disabled(_)) {
        hint
    } else {
        words::COMPOSER_KEYS
    };
    col()
        .w_full()
        .px(size::PADDING)
        .pb(size::PADDING)
        .items_center()
        .child(
            col()
                .key(keys::composer(id))
                .w_full()
                .max_w(size::TRANSCRIPT_WIDTH)
                .gap(size::ROW_GAP)
                .px(size::BUBBLE_PAD_X)
                .py(size::GUTTER)
                .radius(size::BUBBLE_RADIUS)
                .border(size::HAIRLINE, tokens::color(p.line))
                .fill(tokens::color(p.panel))
                .children(note(view, pane.refused.is_some()))
                .children(attach::held_back(pane))
                .children(attach::tray::<S>(m, id, pane))
                .child(auto_grow(input, COMPOSER_LINES.0, COMPOSER_LINES.1))
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(size::GUTTER)
                        .child(
                            row()
                                .items_center()
                                .gap(size::GUTTER)
                                .min_w(0.0)
                                .child(attach::attach_button(mode))
                                .child(attach::care(view))
                                .child(
                                    text(keys_hint)
                                        .key(keys::COMPOSER_KEYS)
                                        .font(tokens::small())
                                        .color(tokens::color(p.text_faint))
                                        .min_w(0.0)
                                        .truncate()
                                        .a11y_hidden(),
                                ),
                        )
                        .child(send::<S>(m, id, mode, can_send)),
                ),
        )
}
