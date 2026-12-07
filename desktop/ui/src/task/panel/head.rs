//! The head of the panel: the four tabs and the button that hides it.

use rune::{el, row, text, El};
use tole_desktop_model::strings::panel as words;
use tole_desktop_model::task::{PanelTab, TaskStop, PANEL_TABS};
use tole_desktop_model::tokens::size;

use super::keys;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::task::page::TaskPane;
use crate::tokens;

/// One tab: pressed, it is the one the body shows.
fn tab<S: Host>(m: &Build, id: &str, tab: PanelTab, selected: bool) -> El {
    let p = tokens::palette();
    let task = id.to_owned();
    el().key(keys::panel_tab(tab))
        .role("tab")
        .label(tab.label())
        .checked(selected)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Task(TaskStop::PanelTab(tab))))
        .h(size::ROW_HEIGHT - size::GUTTER)
        .px(size::GUTTER)
        .items_center()
        .radius(size::RADIUS)
        .fill(tokens::color(if selected { p.raised } else { p.panel }))
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().task.select_panel_tab(&task, tab))
        .child(
            text(tab.label())
                .font(if selected {
                    tokens::body_medium()
                } else {
                    tokens::body()
                })
                .color(tokens::color(if selected {
                    p.text_primary
                } else {
                    p.text_muted
                }))
                .nowrap()
                .a11y_hidden(),
        )
}

/// The button that hides the panel (or shows it again): a box with a bar on
/// its right edge, named by what a press does.
pub fn toggle<S: Host>(m: &Build, id: &str, open: bool) -> El {
    let p = tokens::palette();
    let label = if open { words::HIDE } else { words::SHOW };
    let edge = tokens::color(p.text_muted);
    let glyph = el()
        .a11y_hidden()
        .size(size::ICON, size::ICON)
        .radius(size::RADIUS / 2.0)
        .border(size::HAIRLINE, edge)
        .child(
            row().w_full().h_full().justify_end().child(
                el().w(size::ICON / 3.0)
                    .h_full()
                    .border_sides([size::HAIRLINE, 0.0, 0.0, 0.0], edge),
            ),
        );
    let task = id.to_owned();
    el().key(keys::PANEL_TOGGLE)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Task(TaskStop::PanelToggle)))
        .size(
            size::ROW_HEIGHT - size::GUTTER,
            size::ROW_HEIGHT - size::GUTTER,
        )
        .radius(size::RADIUS)
        .center()
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().task.toggle_panel(&task))
        .child(glyph)
}

/// The tabs and the toggle, under a hairline.
pub fn head<S: Host>(m: &Build, id: &str, pane: &TaskPane) -> El {
    let p = tokens::palette();
    let selected = pane.panel.selected();
    row()
        .w_full()
        .px(size::PADDING)
        .py(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .justify_between()
        .border_sides([0.0, 0.0, size::HAIRLINE, 0.0], tokens::color(p.line))
        .child(
            row()
                .key(keys::PANEL_TABS)
                .role("tablist")
                .label(words::NAME)
                .gap(size::ROW_GAP)
                .items_center()
                .children(
                    PANEL_TABS
                        .iter()
                        .map(|t| tab::<S>(m, id, *t, *t == selected)),
                ),
        )
        .child(toggle::<S>(m, id, true))
}
