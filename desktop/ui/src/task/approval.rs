//! The approval card inside a task (board S4): the card of the request the
//! task waits on, between the transcript and the composer.
//!
//! It is the Approvals page's card, from the same queue
//! (`ShellModel::approvals`): the words, the care level, the two answers and
//! whether they can be pressed are the model's (`task_card`), and a press is
//! `ShellModel::answer_approval`, the one path that sends once. This module
//! chooses where the card sits and adds what only the task has: the link to the
//! request's place on the Approvals page, the line about more requests of the
//! task, and the line that says the request has not loaded when the task waits
//! for an OK and the queue does not list one yet.

use rune::{col, el, text, El, ScrollSpec};
use tole_desktop_model::approvals::{strings, PageStop};
use tole_desktop_model::task::{task_card, Phase, TaskCard, TaskStop, TaskView};
use tole_desktop_model::tokens::size;

use super::keys;
use crate::approvals::{card, note, wrapped};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The place of a control of the card in the page's Tab order.
fn index(m: &Build, stop: PageStop) -> i32 {
    let stop = match stop {
        PageStop::DontAllow => TaskStop::CardDontAllow,
        PageStop::AllowOnce => TaskStop::CardAllowOnce,
        PageStop::Details => TaskStop::CardDetails,
        // The card of a task has no other control of the page's.
        _ => return 0,
    };
    m.tab_index(&Stop::Task(stop))
}

/// The link to the request on the Approvals page.
fn link<S: Host>(m: &Build, id: &str) -> El {
    let p = tokens::palette();
    let id = id.to_owned();
    el().key(keys::card_open(&id))
        .role("button")
        .label(strings::OPEN_IN_APPROVALS)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Task(TaskStop::CardOpenInApprovals)))
        .self_start()
        .px(size::GUTTER)
        .py(size::ROW_GAP)
        .radius(size::RADIUS)
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().open_in_approvals(&id))
        .child(
            text(strings::OPEN_IN_APPROVALS)
                .font(tokens::body())
                .color(tokens::color(p.accent))
                .nowrap()
                .a11y_hidden(),
        )
}

/// The card with what the task adds, in a panel that scrolls inside itself
/// when it is taller than [`size::TASK_CARD_MAX_HEIGHT`].
fn panel<S: Host>(m: &Build, shown: &TaskCard) -> El {
    let p = tokens::palette();
    let c = &shown.card;
    let mut body = col().w_full().gap(size::PADDING);
    if m.approvals.refused(&c.id) {
        body = body.child(
            col()
                .key(keys::CARD_REFUSED)
                .role("alert")
                .w_full()
                .child(note(strings::CALL_REFUSED)),
        );
    }
    body = body
        .child(card::<S>(c, m.approvals.details_open(&c.id), &|stop| {
            index(m, stop)
        }))
        .child(link::<S>(m, &c.id));
    if shown.more > 0 {
        body = body.child(
            wrapped(
                strings::more_in_task(shown.more),
                tokens::caption(),
                p.text_faint,
            )
            .key(keys::CARD_MORE)
            .role("status"),
        );
    }
    col()
        .w_full()
        .max_w(size::TRANSCRIPT_WIDTH)
        .max_h(size::TASK_CARD_MAX_HEIGHT)
        .radius(size::BUBBLE_RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .fill(tokens::color(p.panel))
        .child(
            col()
                .w_full()
                .padding(size::BUBBLE_PAD_X)
                .scroll(ScrollSpec::default())
                .child(body),
        )
}

/// What the task says when it waits for an OK and the queue lists no request
/// of it: where to look, never an empty page.
fn not_loaded() -> El {
    let p = tokens::palette();
    col().w_full().max_w(size::TRANSCRIPT_WIDTH).child(
        wrapped(strings::CARD_NOT_LOADED, tokens::body(), p.amber)
            .key(keys::CARD_NOT_LOADED)
            .role("status"),
    )
}

/// The card area of task `id`, or `None` when no request of it waits and the
/// task does not say it does.
pub fn block<S: Host>(m: &Build, id: &str, view: &TaskView) -> Option<El> {
    let inner = match task_card(&m.approvals.queue, id, m.now_ms) {
        Some(shown) => panel::<S>(m, &shown),
        None if view.status.phase == Phase::WaitingApproval => not_loaded(),
        None => return None,
    };
    Some(
        col()
            .key(keys::CARD_AREA)
            .w_full()
            .px(size::PADDING)
            .pb(size::GUTTER)
            .items_center()
            .child(inner),
    )
}
