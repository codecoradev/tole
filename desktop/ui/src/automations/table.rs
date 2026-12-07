//! The table of automations: a line of column titles, then one line for each
//! automation. A line is a button that picks the automation (its name is one
//! sentence, so a reader says one line per job) beside the switch, which is
//! its own control: the two are siblings, never nested, so each takes its own
//! press and its own Tab stop (the model's order: the row, then its switch).

use rune::{col, row, text, El};
use tole_desktop_model::strings::automations as words;
use tole_desktop_model::tokens::{size, Tone};
use tole_desktop_model::{AutomationRow, AutomationsStop, NextRun, RunOutcome};

use super::cells::{cell, dot, small, switch_cell};
use super::keys;
use super::switch::switch;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The words of a row, in the order a reader hears them: the name, the note
/// and the warning under it, when, where (when it is known), the next run and
/// how the last one ended. The model's own words, joined.
pub fn row_words(row: &AutomationRow) -> Vec<String> {
    let mut out = vec![row.name.clone()];
    out.extend(row.note().map(|n| words::row_note(n).to_owned()));
    out.extend(words::row_warning(row));
    out.push(words::schedule_line(&row.schedule, &row.timezone));
    out.extend(row.folder.clone());
    out.push(words::next_label(&row.next));
    out.push(words::outcome_label(row.last.as_ref()));
    out
}

/// The titles and the rows.
pub fn table<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let view = &m.automations;
    col()
        .key(keys::TABLE)
        .role("table")
        .label(words::TITLE)
        .w_full()
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .child(titles())
        .children(view.page.rows.iter().enumerate().map(|(at, r)| {
            let selected = view.page.selected.as_ref() == Some(&r.id);
            let busy = view.toggling.as_ref() == Some(&r.id);
            line::<S>(m, at, r, selected, busy)
        }))
}

/// The column titles, as the model names them.
fn titles() -> El {
    let p = tokens::palette();
    let [name, when, folder, next, last, on] = words::COLUMN_NAMES;
    let heading = |words: &'static str| {
        text(words)
            .role("columnheader")
            .font(tokens::caption())
            .color(tokens::color(p.text_faint))
    };
    let title = |width: Option<f32>, words: &'static str| cell(width).child(heading(words));
    row()
        .key(keys::HEAD)
        .role("row")
        .w_full()
        .px(size::CARD_PADDING)
        .py(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(size::GUTTER)
                .child(title(None, name))
                .child(title(Some(size::COL_WHEN), when))
                .child(title(Some(size::COL_FOLDER), folder))
                .child(title(Some(size::COL_NEXT), next))
                .child(title(Some(size::COL_LAST), last)),
        )
        .child(switch_cell().child(heading(on)))
}

/// One line: the button that picks the row, then its switch.
fn line<S: Host>(m: &Build, at: usize, r: &AutomationRow, selected: bool, busy: bool) -> El {
    let p = tokens::palette();
    let id = r.id.clone();
    let pick = row()
        .key(keys::row(at))
        .role("button")
        .label(row_words(r).join(", "))
        .checked(selected)
        .focusable(true)
        .press_on_return()
        .tab_index(m.tab_index(&Stop::Automation(AutomationsStop::Row(id.clone()))))
        .grow(1.0)
        .min_w(0.0)
        .min_h(size::ROW_HEIGHT)
        .py(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .radius(size::RADIUS)
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().automations_select(&id))
        .child(name_cell(at, r))
        .child(plain(
            size::COL_WHEN,
            words::schedule_line(&r.schedule, &r.timezone),
        ))
        .child(plain(
            size::COL_FOLDER,
            r.folder
                .clone()
                .unwrap_or_else(|| words::NO_FOLDER.to_owned()),
        ))
        .child(next_cell(r))
        .child(last_cell(at, r));
    row()
        .key(keys::line(at))
        .role("row")
        .w_full()
        .px(size::CARD_PADDING)
        .gap(size::GUTTER)
        .items_center()
        .border_sides([size::HAIRLINE, 0.0, 0.0, 0.0], tokens::color(p.line))
        .fill(if selected {
            tokens::color(p.raised)
        } else {
            rune::Color::TRANSPARENT
        })
        .child(pick)
        .child(switch_cell().child(switch::<S>(m, at, r, busy)))
}

/// The name, with the note and the warning under it.
fn name_cell(at: usize, r: &AutomationRow) -> El {
    let p = tokens::palette();
    cell(None)
        .key(keys::name(at))
        .child(
            text(r.name.clone())
                .font(tokens::body_medium())
                .color(tokens::color(p.text_primary))
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .children(
            r.note()
                .map(|n| small(words::row_note(n), Tone::Attention).a11y_hidden()),
        )
        .children(words::row_warning(r).map(|w| small(w, Tone::Attention).a11y_hidden()))
}

/// A cell of plain secondary text.
fn plain(width: f32, words: String) -> El {
    let p = tokens::palette();
    cell(Some(width)).child(
        text(words)
            .font(tokens::body())
            .color(tokens::color(p.text_secondary))
            .min_w(0.0)
            .a11y_hidden(),
    )
}

/// The next run: faint while the job is paused.
fn next_cell(r: &AutomationRow) -> El {
    let p = tokens::palette();
    let ink = if matches!(r.next, NextRun::Paused) {
        p.text_faint
    } else {
        p.text_secondary
    };
    cell(Some(size::COL_NEXT)).child(
        text(words::next_label(&r.next))
            .font(tokens::body())
            .color(tokens::color(ink))
            .min_w(0.0)
            .a11y_hidden(),
    )
}

/// How the last run ended, with the dot of its tone.
fn last_cell(at: usize, r: &AutomationRow) -> El {
    let p = tokens::palette();
    let tone = r.last.as_ref().map_or(Tone::Neutral, RunOutcome::tone);
    cell(Some(size::COL_LAST)).key(keys::last(at)).child(
        row()
            .gap(size::GUTTER)
            .items_center()
            .child(dot(tone))
            .child(
                text(words::outcome_label(r.last.as_ref()))
                    .font(tokens::body())
                    .color(tokens::color(p.text_secondary))
                    .min_w(0.0)
                    .a11y_hidden(),
            ),
    )
}
