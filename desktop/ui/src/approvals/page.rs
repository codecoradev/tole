//! The Approvals page (board S5): a bar that says what waits and that an
//! answer is final, the list on the left and the card of the picked request on
//! the right.
//!
//! A pure function of the model's queue (`ShellModel::approvals`) and the
//! shell's clock: the rows, the words and the care levels are the model's.

use rune::{col, row, text, El, ScrollSpec};
use tole_desktop_model::approvals::{strings, Tab};
use tole_desktop_model::tokens::size;

use super::parts::note;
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
    col()
        .key(keys::PAGE)
        .w_full()
        .h_full()
        .child(bar)
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(list::pane::<S>(m, &st, &rows))
                .child(detail::<S>(m)),
        )
}

/// The card of the picked request, or what to do when none is picked.
fn detail<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let queue = &m.approvals.queue;
    let selected = queue.selected_card(m.now_ms);
    let mut body = col()
        .w_full()
        .padding(size::PADDING)
        .gap(size::PADDING);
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
