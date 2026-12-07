//! The foot of the form: the cost check, what it says, what stands in the way
//! of starting, and the "Start discussion" button.
//!
//! Starting spends tokens, so the button is a control only while the model's
//! gate says it is ready (`StartGate::Ready`: the form is complete and the
//! cost was checked for exactly this form). In every other state it is a quiet
//! label with no Tab stop and no press, and the line beside it says why. One
//! press sends one start: the page locks until the serve answers.

use rune::{col, row, text, El};
use tole_desktop_model::discussions::{DiscussionStop, StartGate};
use tole_desktop_model::strings::discussions as words;
use tole_desktop_model::tokens::size;

use super::keys;
use super::parts::{caption, disabled_button, heading, words as wrapped};
use crate::approvals::parts::{button, note, Look};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The cost check, its answer, the notes and the start.
pub fn block<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let page = &m.discussions.page;
    let gate = page.start_gate();
    let index = |stop| m.tab_index(&Stop::Discussion(stop));
    let shown = page.shown_estimate();
    let can_check = matches!(gate, StartGate::NeedsEstimate | StartGate::Ready);
    let check = if can_check {
        button::<S>(
            keys::ESTIMATE.to_owned(),
            if shown.is_some() {
                words::ESTIMATE_AGAIN
            } else {
                words::ESTIMATE_BUTTON
            },
            Look::Plain,
            index(DiscussionStop::Estimate),
            |s: &mut S| s.shell_mut().discussions_estimate(),
        )
    } else {
        disabled_button(keys::ESTIMATE, words::ESTIMATE_BUTTON)
    };
    let start = match gate {
        StartGate::Ready => button::<S>(
            keys::START.to_owned(),
            words::START_BUTTON,
            Look::Accent,
            index(DiscussionStop::Start),
            |s: &mut S| s.shell_mut().discussions_start(),
        ),
        StartGate::Sending => disabled_button(keys::START, words::START_SENDING),
        _ => disabled_button(keys::START, words::START_BUTTON),
    };
    let notes = words::form_notes(&page.view.estimate, &page.view.start, page.note)
        .into_iter()
        .enumerate()
        .map(|(at, line)| note(line).key(keys::form_note(at)));
    let mut block = col()
        .key(keys::ESTIMATE_BOX)
        .role("group")
        .label(words::ESTIMATE_TITLE)
        .w_full()
        .gap(size::GUTTER)
        .padding(size::PADDING)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .fill(tokens::color(p.panel));
    if let Some(e) = shown {
        block = block.child(heading(words::ESTIMATE_TITLE, 3));
        let mut at = 0;
        for line in e.plan.lines().filter(|l| !l.trim().is_empty()) {
            block = block.child(
                wrapped(line.to_owned(), tokens::body(), p.text_secondary)
                    .key(keys::estimate_line(at)),
            );
            at += 1;
        }
        for line in &e.advice {
            block = block.child(
                wrapped(line.clone(), tokens::small(), p.amber).key(keys::estimate_line(at)),
            );
            at += 1;
        }
        block = block.child(
            wrapped(words::estimate_limits(e), tokens::small(), p.text_muted)
                .key(keys::estimate_line(at)),
        );
    } else if page.estimate_is_stale() {
        block = block.child(caption(words::ESTIMATE_STALE));
    }
    block
        .children(notes)
        .child(
            text(words::gate_hint(gate))
                .key(keys::START_HINT)
                .role("status")
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .wrap()
                .min_w(0.0),
        )
        .child(
            row()
                .w_full()
                .gap(size::GUTTER)
                .items_center()
                .child(check)
                .child(start),
        )
}
