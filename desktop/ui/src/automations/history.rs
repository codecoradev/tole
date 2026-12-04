//! The history of the selected automation ("what happened"), under the table:
//! one line for each run with the colour of its result, what it printed, and
//! for a run that stopped to ask the link to the request in Approvals.

use rune::{col, row, text, El};
use tole_desktop_model::strings::automations as words;
use tole_desktop_model::tokens::{size, Tone};
use tole_desktop_model::{AutomationsStop, RunEntry};

use super::cells::{card_title, dot, small};
use super::keys;
use super::notices::notice;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The panel, or nothing while no automation is selected.
pub fn history<S: Host>(m: &Build) -> Option<El> {
    let p = tokens::palette();
    let view = &m.automations;
    let name = view.page.row(view.page.selected.as_ref()?)?.name.clone();
    let st = view.standing();
    let entries = &view.page.history;
    let title = words::history_title(&name);
    let mut panel = col()
        .key(keys::HISTORY)
        .role("region")
        .label(title.clone())
        .w_full()
        .gap(size::GUTTER)
        .child(
            text(title)
                .role("heading")
                .level(3)
                .font(card_title())
                .color(tokens::color(p.text_primary)),
        );
    if let Some(line) = st.history_text(entries.len()) {
        panel = panel.child(
            text(line)
                .key(keys::HISTORY_TEXT)
                .role("status")
                .label(line)
                .font(tokens::body())
                .color(tokens::color(p.text_faint)),
        );
    }
    if !entries.is_empty() {
        panel = panel.child(
            col()
                .key(keys::RUNS)
                .role("list")
                .label(words::history_title(&name))
                .w_full()
                .gap(size::GUTTER)
                .children(entries.iter().enumerate().map(|(at, e)| run::<S>(m, at, e))),
        );
    }
    Some(
        panel.children(
            st.history_notices(entries)
                .into_iter()
                .enumerate()
                .map(|(at, text)| notice(keys::history_notice(at), text, None)),
        ),
    )
}

/// One run: its line, what it printed, and the link when it has one.
fn run<S: Host>(m: &Build, at: usize, entry: &RunEntry) -> El {
    let p = tokens::palette();
    let line = row()
        .gap(size::GUTTER)
        .items_center()
        .child(dot(entry.outcome.tone()))
        .child(
            text(words::run_line(entry))
                .font(tokens::body())
                .color(tokens::color(p.text_secondary))
                .min_w(0.0),
        );
    let mut item = col()
        .key(keys::run(at))
        .role("listitem")
        .w_full()
        .gap(size::ROW_GAP)
        .child(line);
    if !entry.output.is_empty() {
        item = item.child(small(entry.output.clone(), Tone::Neutral));
    }
    if entry.output_truncated {
        item = item.child(small(words::OUTPUT_CUT, Tone::Neutral));
    }
    if let Some(approval) = entry.approval_link() {
        item = item.child(open::<S>(m, at, entry, approval));
    }
    item
}

/// "Open in Approvals": a Tab stop the model lists only for a run whose
/// request is known. Its name says which run, because several can ask.
fn open<S: Host>(m: &Build, at: usize, entry: &RunEntry, approval: &str) -> El {
    let p = tokens::palette();
    let approval = approval.to_owned();
    let stop = Stop::Automation(AutomationsStop::OpenInApprovals(entry.fire_id.clone()));
    row()
        .key(keys::open(at))
        .role("button")
        .label(format!(
            "{}, {}",
            words::OPEN_IN_APPROVALS,
            words::run_time(entry.scheduled_for)
        ))
        .focusable(true)
        .press_on_return()
        .tab_index(m.tab_index(&stop))
        .px(size::GUTTER)
        .py(size::ROW_GAP)
        .radius(size::RADIUS)
        .center()
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().automations_open_approval(&approval))
        .child(
            text(words::OPEN_IN_APPROVALS)
                .font(tokens::body())
                .color(tokens::color(p.accent))
                .nowrap()
                .a11y_hidden(),
        )
}
