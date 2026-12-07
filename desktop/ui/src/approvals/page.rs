//! The Approvals page (board S5): a bar that says what waits and that an
//! answer is final, the list on the left and the card of the picked request on
//! the right.
//!
//! A pure function of the model's queue (`ShellModel::approvals`) and the
//! shell's clock: the rows, the words and the care levels are the model's.

use rune::{col, row, text, El, ScrollSpec};
use tole_desktop_model::approvals::{strings, ApprovalCard, PageStop, Tab};
use tole_desktop_model::strings::start_problem_text;
use tole_desktop_model::task::is_session_id;
use tole_desktop_model::tokens::size;

use super::parts::{note, wrapped};
use super::{card, keys, list};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The body of the Approvals section.
pub fn page<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let st = m.approvals.standing();
    let queue = &m.approvals.queue;
    let rows = queue.rows(queue.tab(), m.now_ms);
    // The header above already names the page, so the bar says what is waiting
    // and that an answer is final.
    let bar = row()
        .key(keys::BAR)
        .w_full()
        .h(size::TOPBAR_HEIGHT)
        .px(size::PADDING)
        .items_center()
        .border_sides([0.0, 0.0, size::HAIRLINE, 0.0], tokens::color(p.line))
        .child(
            text(st.top_line())
                .font(tokens::caption())
                .color(tokens::color(p.text_muted))
                .min_w(0.0)
                .truncate(),
        );
    col().key(keys::PAGE).w_full().h_full().child(bar).child(
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(list::pane::<S>(m, &st, &rows))
            .child(detail::<S>(m)),
    )
}

/// "Open the task": the link from a card back to its task, when the request
/// has one (a helper's has none) in the serve's own id form. If the host could
/// not open it, the line under the link says why, in the model's words.
fn task_link<S: Host>(m: &Build, c: &ApprovalCard) -> Option<El> {
    let p = tokens::palette();
    if !c.session_id.as_deref().is_some_and(is_session_id) {
        return None;
    }
    let id = c.id.clone();
    let link = rune::el()
        .key(keys::open_task(&c.id))
        .role("button")
        .label(strings::OPEN_THE_TASK)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Approvals(PageStop::OpenTask)))
        .self_start()
        .px(size::GUTTER)
        .py(size::ROW_GAP)
        .radius(size::RADIUS)
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().open_approval_task(&id))
        .child(
            text(strings::OPEN_THE_TASK)
                .font(tokens::body())
                .color(tokens::color(p.accent))
                .nowrap()
                .a11y_hidden(),
        );
    let problem = m
        .approvals
        .open_asked(&c.id)
        .then_some(m.start_problem)
        .flatten()
        .map(start_problem_text);
    Some(
        col()
            .w_full()
            .gap(size::ROW_GAP)
            .child(link)
            .children(problem.map(|words| {
                wrapped(words, tokens::caption(), p.amber)
                    .key(keys::open_task_problem(&c.id))
                    .role("status")
            })),
    )
}

/// The card of the picked request, or what to do when none is picked.
fn detail<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let queue = &m.approvals.queue;
    let selected = queue.selected_card(m.now_ms);
    let mut body = col().w_full().padding(size::PADDING).gap(size::PADDING);
    match &selected {
        Some(c) => {
            if m.approvals.refused(&c.id) {
                body = body.child(
                    col()
                        .key(keys::REFUSED)
                        .role("alert")
                        .w_full()
                        .child(note(strings::CALL_REFUSED)),
                );
            }
            let index = |stop| m.tab_index(&Stop::Approvals(stop));
            body = body.child(card::card::<S>(c, m.approvals.details_open(&c.id), &index));
            body = body.children(task_link::<S>(m, c));
        }
        None => {
            let words = match queue.tab() {
                Tab::Waiting => strings::NO_CARD,
                Tab::Decided => strings::NO_CARD_DECIDED,
            };
            body = body.child(
                text(words)
                    .key(keys::NO_CARD)
                    .font(tokens::body())
                    .color(tokens::color(p.text_faint))
                    .wrap(),
            );
        }
    }
    col()
        .key(keys::DETAIL)
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .scroll(ScrollSpec::default())
        .child(body)
}
