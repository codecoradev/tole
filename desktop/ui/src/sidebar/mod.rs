//! The sidebar: search, the status filter, the tabs and the task list, all
//! from the model's `SidebarView` (the groups, the counts and the keyboard
//! order), `SidebarFilter` and `ViewPrefs` (width, folded groups).
//!
//! Nothing here filters, counts or orders: the view is built by
//! `SidebarView::build` and drawn as it comes.

mod group;
mod search;
mod tabs;
mod task_row;

use rune::{col, text, El, ScrollSpec};
use tole_desktop_model::tokens::size;
use tole_desktop_model::{strings, SidebarTab, SidebarView};

use crate::build::Build;
use crate::model::Host;
use crate::{keys, tokens};

pub use task_row::words as row_words;

/// The sidebar column. Its width is the owner's (`ViewPrefs`).
pub fn sidebar<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let view = m.sidebar_view();
    let mut head = col()
        .w_full()
        .gap(size::GUTTER)
        .px(size::GUTTER)
        .py(size::GUTTER);
    if m.state.sample_data() {
        head = head.child(
            text(strings::FOLDERS_SAMPLE_NOTE)
                .key(keys::SAMPLE_NOTE)
                .font(tokens::small())
                .color(tokens::color(p.text_faint))
                .min_w(0.0)
                .truncate(),
        );
    }
    head = head
        .child(search::field::<S>(m))
        .child(tabs::filter::<S>(m))
        .child(tabs::tabs::<S>(m, &view));
    col()
        .key(keys::SIDEBAR)
        .role("complementary")
        .label(strings::FOLDERS_CAPTION)
        .w(f32::from(
            u16::try_from(m.prefs.sidebar_width()).unwrap_or(u16::MAX),
        ))
        .h_full()
        .fill(tokens::color(p.panel))
        .border_sides([0.0, size::HAIRLINE, 0.0, 0.0], tokens::color(p.line))
        .child(head)
        .child(list::<S>(m, &view))
        .children(note(m))
}

/// The model's sentence about the list (only the open tasks, a partial index),
/// under it and outside the scroll, so it stays in sight.
fn note(m: &Build) -> Option<El> {
    let p = tokens::palette();
    let note = m.list_note?;
    Some(
        text(strings::list_note(note))
            .key(keys::LIST_NOTE)
            .font(tokens::small())
            .color(tokens::color(p.text_muted))
            .px(size::PADDING)
            .py(size::GUTTER),
    )
}

/// The groups and their rows in a scrolling column; when nothing is listed,
/// the model's words for why (but nothing for a list that is not known yet).
fn list<S: Host>(m: &Build, view: &SidebarView) -> El {
    let p = tokens::palette();
    let body = col()
        .w_full()
        .px(size::GUTTER)
        .pb(size::GUTTER)
        .gap(size::GUTTER)
        .children(view.groups.iter().map(|g| group::group::<S>(m, g)));
    let mut list = col()
        .key(keys::LIST)
        .role("list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(body);
    if view.is_empty_result() {
        let narrowed = m.filter.is_narrowed() || m.filter.tab != SidebarTab::All;
        list = list.child(
            text(if narrowed {
                strings::SIDEBAR_NO_MATCH
            } else {
                strings::SIDEBAR_NO_TASKS
            })
            .key(keys::LIST_EMPTY)
            .font(tokens::body())
            .color(tokens::color(p.text_muted))
            .px(size::PADDING)
            .py(size::GUTTER),
        );
    }
    list
}
