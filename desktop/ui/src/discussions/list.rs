//! The list pane of the Discussions page (board S15): the title with Refresh
//! and New, the lines about what the list cannot be trusted for, and the
//! discussions in the model's groups (needs you, running, open, finished).
//!
//! The groups, the tags, the lines under a question and the stand-ins are the
//! model's (`DiscussionsPage::list_body`, `ListState::rows_in`,
//! `strings::discussions`); this draws them. A list nobody read is never an
//! empty one: "No discussions yet" is said only for a list the model knows.

use rune::{col, el, row, text, El, ScrollSpec};
use tole_desktop_model::discussions::{DiscussionRow, DiscussionStop, Group, ListBody, Pane};
use tole_desktop_model::strings::discussions as words;
use tole_desktop_model::tokens::size;
use tole_desktop_model::Load;

use super::keys;
use super::parts::{caption, status_line};
use crate::approvals::parts::{button, note, pill, Look};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The pane: `size::LIST_WIDTH` wide, scrolling.
pub fn pane<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let page = &m.discussions.page;
    let body = match page.list_body() {
        ListBody::Reading => status_line(keys::LIST_STATUS, words::LIST_READING, None),
        ListBody::Failed => {
            let why = match &page.view.list.load {
                Load::Failed(why) => Some(why.as_str()),
                _ => None,
            };
            status_line(keys::LIST_STATUS, words::LIST_FAILED, why)
        }
        ListBody::Empty => status_line(keys::LIST_STATUS, words::LIST_EMPTY, None),
        // Everything listed was left out: the notes say how many, and "no
        // discussions yet" would contradict them.
        ListBody::NoneShown => el().key(keys::LIST_STATUS),
        ListBody::Rows => rows::<S>(m),
    };
    let notes = page
        .list_notes()
        .into_iter()
        .enumerate()
        .map(|(at, line)| note(line).key(keys::list_note(at)));
    col()
        .key(keys::LIST)
        .role("region")
        .label(words::LIST_LABEL)
        .w(size::LIST_WIDTH)
        .h_full()
        .shrink()
        .border_sides([0.0, 0.0, size::HAIRLINE, 0.0], tokens::color(p.line))
        .child(header::<S>(m))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(size::GUTTER)
                .gap(size::GUTTER)
                .scroll(ScrollSpec::default())
                .children(notes)
                .child(body),
        )
        .child(
            el().w_full()
                .padding(size::PADDING)
                .child(caption(words::FOOTNOTE)),
        )
}

/// The title, Refresh and New.
fn header<S: Host>(m: &Build) -> El {
    let page = &m.discussions.page;
    let refreshing = matches!(page.view.list.load, Load::Loading);
    let index = |stop| m.tab_index(&Stop::Discussion(stop));
    let refresh = button::<S>(
        keys::REFRESH.to_owned(),
        if refreshing {
            words::REFRESHING
        } else {
            words::REFRESH
        },
        Look::Plain,
        index(DiscussionStop::Refresh),
        |s: &mut S| s.shell_mut().discussions_refresh(),
    );
    let new = button::<S>(
        keys::NEW.to_owned(),
        words::NEW,
        Look::Accent,
        index(DiscussionStop::New),
        |s: &mut S| s.shell_mut().discussions_new(),
    );
    row()
        .w_full()
        .items_center()
        .gap(size::GUTTER)
        .padding(size::PADDING)
        .child(super::parts::heading(words::TITLE, 2).grow(1.0).min_w(0.0))
        .child(refresh)
        .child(new)
}

/// The groups that have rows, each with its heading.
fn rows<S: Host>(m: &Build) -> El {
    let page = &m.discussions.page;
    let mut at = 0;
    let mut out = col()
        .key(keys::ROWS)
        .role("list")
        .label(words::LIST_LABEL)
        .w_full()
        .gap(size::GUTTER);
    let mut heading_at = 0;
    for group in Group::ALL {
        let rows: Vec<&DiscussionRow> = page.view.list.rows_in(group).collect();
        if rows.is_empty() {
            continue;
        }
        let mut block = col().w_full().gap(size::ROW_GAP).child(
            caption(words::group_title(group))
                .key(keys::group(heading_at))
                .role("heading")
                .level(3),
        );
        heading_at += 1;
        for r in rows {
            block = block.child(one::<S>(m, at, r));
            at += 1;
        }
        out = out.child(block);
    }
    out
}

/// One discussion: its question and its tag, then what it used.
fn one<S: Host>(m: &Build, at: usize, r: &DiscussionRow) -> El {
    let p = tokens::palette();
    let page = &m.discussions.page;
    let selected = page.pane == Pane::Report(r.id.clone());
    let id = r.id.clone();
    let question = r
        .question
        .clone()
        .unwrap_or_else(|| words::NO_QUESTION_SHOWN.to_owned());
    let line = words::row_line(r);
    let first = row()
        .w_full()
        .gap(size::GUTTER)
        .items_center()
        .child(
            text(question)
                .font(tokens::body_medium())
                .color(tokens::color(p.text_primary))
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .child(pill(words::row_tag(r), p.tone(words::row_tone(r)), p.raised).a11y_hidden());
    let mut frame = col()
        .key(keys::row(at))
        .role("button")
        .label(words::row_label(r))
        .checked(selected)
        .focusable(true)
        .press_on_return()
        .tab_index(m.tab_index(&Stop::Discussion(DiscussionStop::Row(r.id.clone()))))
        .w_full()
        .min_h(size::LIST_ROW_HEIGHT)
        .gap(size::ROW_GAP)
        .px(size::GUTTER)
        .py(size::GUTTER)
        .radius(size::RADIUS)
        .border(
            size::HAIRLINE,
            tokens::color(if selected { p.accent } else { p.line }),
        )
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().discussions_row(&id))
        .child(first);
    if !line.is_empty() {
        frame = frame.child(
            text(line)
                .font(tokens::caption())
                .color(tokens::color(p.text_muted))
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        );
    }
    if selected {
        frame = frame.fill(tokens::color(p.raised));
    }
    frame
}
