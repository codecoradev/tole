//! The Files tab: the search box and the sort button, and the rows.
//!
//! The serve cannot list a task's files today, so a live window shows the
//! tab as unavailable and none of this is on screen; a scene and the tests
//! give it rows, as a serve that can list them would.

use rune::{col, edit_access, el, row, text, text_input, El};
use tole_desktop_model::strings::panel as words;
use tole_desktop_model::task::{PanelFile, TaskStop};
use tole_desktop_model::tokens::size;

use super::{keys, lists};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::task::page::TaskPane;
use crate::tokens;

/// The search box and the sort button.
pub fn controls<S: Host>(m: &Build, id: &str, pane: &TaskPane) -> El {
    let p = tokens::palette();
    let (edit, change, sort_task) = (id.to_owned(), id.to_owned(), id.to_owned());
    let input = text_input(&pane.search, tokens::body())
        .key(keys::PANEL_SEARCH_INPUT)
        .label(words::SEARCH_HINT)
        .single_line()
        .color(tokens::color(p.text_primary))
        .placeholder(words::SEARCH_HINT, tokens::color(p.text_faint))
        .tab_index(m.tab_index(&Stop::Task(TaskStop::PanelSearch)))
        .on_edit(edit_access(move |s: &mut S| {
            s.shell_mut().task.panel_search_mut(&edit)
        }))
        .on_input_change(move |s: &mut S, _| s.shell_mut().task.panel_search_changed(&change))
        .grow(1.0)
        .min_w(0.0);
    let sort = format!("{}{}", words::SORT_PREFIX, pane.panel.files_sort().label());
    row()
        .w_full()
        .gap(size::GUTTER)
        .items_center()
        .child(
            row()
                .key(keys::PANEL_SEARCH)
                .role("search")
                .label(words::SEARCH_HINT)
                .grow(1.0)
                .min_w(0.0)
                .h(size::ROW_HEIGHT - size::GUTTER)
                .px(size::GUTTER)
                .items_center()
                .radius(size::RADIUS)
                .fill(tokens::color(p.raised))
                .child(input),
        )
        .child(
            el().key(keys::PANEL_SORT)
                .role("button")
                .label(sort.clone())
                .focusable(true)
                .tab_index(m.tab_index(&Stop::Task(TaskStop::PanelSort)))
                .h(size::ROW_HEIGHT - size::GUTTER)
                .px(size::GUTTER)
                .items_center()
                .radius(size::RADIUS)
                .border(size::HAIRLINE, tokens::color(p.line))
                .hover_fill(tokens::color(p.raised))
                .on_press(move |s: &mut S| s.shell_mut().task.cycle_panel_sort(&sort_task))
                .child(
                    text(sort)
                        .font(tokens::small())
                        .color(tokens::color(p.text_secondary))
                        .nowrap()
                        .a11y_hidden(),
                ),
        )
}

/// One file: its path, and its size when the source knows it.
fn file(at: usize, f: &PanelFile) -> El {
    let tag = f.bytes.map(words::bytes_text);
    lists::line(at, &f.path, tag.as_deref())
}

/// The summary and the rows of the visible list, with a line for the rest.
pub fn rows(inner: El, pane: &TaskPane) -> El {
    let p = tokens::palette();
    let (shown, more) = pane.panel.files_shown();
    let list = col()
        .role("list")
        .label(tole_desktop_model::task::PanelTab::Files.label())
        .w_full()
        .children(shown.iter().enumerate().map(|(at, f)| file(at, f)));
    let inner = inner
        .child(lists::summary(pane.panel.files_summary()))
        .child(list);
    if more == 0 {
        return inner;
    }
    let said = words::more_files_text(more);
    inner.child(
        text(said.clone())
            .key(keys::PANEL_NOTE)
            .role("status")
            .label(said)
            .font(tokens::small())
            .color(tokens::color(p.text_faint)),
    )
}
