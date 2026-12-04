//! The list pane of the Approvals page (board S5): the Waiting and Decided
//! tabs, the lines about what the list cannot be trusted for, and the rows.
//!
//! The rows, the tab names and counts, the empty and unknown texts and the
//! notices are the model's (`ApprovalsState::rows`, `Standing`); this draws
//! them. An unknown list never reads as an empty one: "Nothing is waiting" is
//! said only for a list the model knows.

use rune::{col, el, row, text, El, ScrollSpec};
use tole_desktop_model::approvals::{strings, Care, PageStop, Row, Standing, Tab};
use tole_desktop_model::tokens::{size, tint, Rgb};

use super::keys;
use super::parts::{note, outcome_colours, pill};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The pane: `size::LIST_WIDTH` wide, scrolling.
pub fn pane<S: Host>(m: &Build, st: &Standing, rows: &[Row]) -> El {
    let p = tokens::palette();
    let tab = m.approvals.tab();
    let body = if rows.is_empty() {
        text(st.empty_text(tab))
            .key(keys::EMPTY)
            .font(tokens::body())
            .color(tokens::color(p.text_faint))
            .wrap()
            .px(size::PADDING)
            .py(size::GUTTER)
    } else {
        col()
            .key(keys::ROWS)
            .role("list")
            .w_full()
            .gap(size::ROW_GAP)
            .px(size::GUTTER)
            .children(rows.iter().map(|r| one::<S>(m, r)))
    };
    let notices = st
        .notices(rows.len())
        .into_iter()
        .enumerate()
        .map(|(at, words)| {
            el().w_full()
                .px(size::GUTTER)
                .pb(size::GUTTER)
                .child(note(words).key(keys::notice(at)))
        });
    col()
        .key(keys::LIST)
        .role("region")
        .label(strings::ALL_FOLDERS)
        .w(size::LIST_WIDTH)
        .h_full()
        .border_sides([0.0, 0.0, size::HAIRLINE, 0.0], tokens::color(p.line))
        .child(tabs::<S>(m, st))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .children(notices)
                .child(body),
        )
}

/// The two tabs and the folder scope.
fn tabs<S: Host>(m: &Build, st: &Standing) -> El {
    let p = tokens::palette();
    row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(size::GUTTER)
        .padding(size::GUTTER)
        .child(
            row()
                .key(keys::TABS)
                .role("tablist")
                .gap(size::ROW_GAP)
                .child(tab_button::<S>(m, st, Tab::Waiting))
                .child(tab_button::<S>(m, st, Tab::Decided)),
        )
        .child(
            // The list landmark is already named by these words: a reader hears
            // them once, from the region.
            text(strings::ALL_FOLDERS)
                .font(tokens::caption())
                .color(tokens::color(p.text_faint))
                .nowrap()
                .a11y_hidden(),
        )
}

fn tab_button<S: Host>(m: &Build, st: &Standing, tab: Tab) -> El {
    let p = tokens::palette();
    let shown = m.approvals.tab() == tab;
    let stop = match tab {
        Tab::Waiting => PageStop::TabWaiting,
        Tab::Decided => PageStop::TabDecided,
    };
    let words = st.tab_label(tab);
    row()
        .key(keys::tab(tab))
        .role("tab")
        .label(words.clone())
        .checked(shown)
        .focus_selected(shown)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Approvals(stop)))
        .h(size::ROW_HEIGHT)
        .px(size::GUTTER)
        .items_center()
        .radius(size::RADIUS)
        .fill(if shown {
            tokens::color(p.raised)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().select_approvals_tab(tab))
        .child(
            text(words)
                .font(tokens::body())
                .color(tokens::color(if shown {
                    p.text_primary
                } else {
                    p.text_muted
                }))
                .nowrap()
                .a11y_hidden(),
        )
}

/// The ink of the status at the right of a row.
fn status_ink(r: &Row) -> Rgb {
    match r.outcome {
        None => tokens::palette().amber,
        Some(outcome) => outcome_colours(outcome).0,
    }
}

/// What the row says at its right: the time left, or how it ended.
fn status(r: &Row) -> Option<String> {
    r.left
        .clone()
        .or_else(|| r.outcome_label.map(str::to_owned))
}

/// The words of a row in the order a reader hears them: the title (which says
/// when the file is outside the folder), the subject, the time left or the
/// outcome, and where it came from.
pub fn words(r: &Row) -> Vec<String> {
    let mut out = vec![r.title.clone(), r.subject.clone()];
    out.extend(status(r));
    if r.from_helper {
        out.push(strings::from_helper(""));
    }
    out
}

fn one<S: Host>(m: &Build, r: &Row) -> El {
    let p = tokens::palette();
    let id = r.id.clone();
    let title_ink = if r.care == Care::Danger {
        p.danger
    } else {
        p.text_primary
    };
    let mut first = row().w_full().gap(size::GUTTER).items_center().child(
        text(strings::list_title(r.wording))
            .font(tokens::body())
            .color(tokens::color(title_ink))
            .grow(1.0)
            .min_w(0.0)
            .truncate()
            .a11y_hidden(),
    );
    // Its own chip, never part of the cut text: a long title may be
    // ellipsised, the mark that the file is outside the folder not.
    if r.outside_folder {
        first =
            first.child(pill(strings::LIST_OUTSIDE_CHIP, p.danger, tint::REMOVED).a11y_hidden());
    }
    if let Some(words) = status(r) {
        first = first.child(
            text(words)
                .font(tokens::caption())
                .color(tokens::color(status_ink(r)))
                .nowrap()
                .a11y_hidden(),
        );
    }
    let frame = col()
        .key(keys::row(&r.id))
        .role("button")
        .label(words(r).join(", "))
        .checked(r.selected)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Approvals(PageStop::Row(r.id.clone()))))
        .w_full()
        .min_h(size::LIST_ROW_HEIGHT)
        .gap(size::ROW_GAP)
        .px(size::GUTTER)
        .py(size::GUTTER)
        .radius(size::RADIUS)
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().select_approval(&id))
        .child(first)
        .child(
            text(r.subject.clone())
                .font(tokens::caption())
                .color(tokens::color(p.text_muted))
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .children(r.from_helper.then(|| {
            text(strings::from_helper(""))
                .font(tokens::caption())
                .color(tokens::color(p.text_faint))
                .nowrap()
                .a11y_hidden()
        }));
    match (r.selected, r.outcome) {
        (true, None) => frame
            .fill(tokens::color(tint::WARNING))
            .border(size::HAIRLINE, tokens::color(tint::WARNING_LINE)),
        (true, Some(_)) => frame.fill(tokens::color(p.raised)),
        _ => frame,
    }
}
