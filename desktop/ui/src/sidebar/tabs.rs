//! The status filter and the tabs above the list.

use rune::{el, row, text, El};
use tole_desktop_model::tokens::size;
use tole_desktop_model::{strings, SidebarStop, SidebarTab, SidebarView, StatusFilter};

use crate::focus::{self, Stop};
use crate::model::{Host, ShellModel};
use crate::{keys, tokens};

/// The status chips: one Tab stop for the group, arrow keys move inside it,
/// pressing the chip that is on turns the filter off.
pub fn filter<S: Host>(m: &ShellModel) -> El {
    let index = focus::tab_index(m, &Stop::Sidebar(SidebarStop::Filter));
    // The model's own stop key says which chip Tab lands on; the others are
    // reached by the arrow keys.
    let landing = focus::key(&Stop::Sidebar(SidebarStop::Filter), m);
    row()
        .key(keys::FILTER)
        .role("toolbar")
        .focus_group()
        .w_full()
        .gap(size::GUTTER / 2.0)
        .children(StatusFilter::ALL.map(|status| {
            let key = keys::status_filter(status);
            let landing_here = landing.as_deref() == Some(key.as_str());
            chip::<S>(m, status, key, index, landing_here)
        }))
}

fn chip<S: Host>(
    m: &ShellModel,
    status: StatusFilter,
    key: String,
    index: i32,
    landing: bool,
) -> El {
    let p = tokens::palette();
    let on = m.filter.status == Some(status);
    let name = strings::status_filter_label(status);
    el().key(key)
        .role("button")
        .label(name)
        .checked(on)
        .focusable(true)
        .focus_selected(landing)
        .tab_index(index)
        .h(size::TAG_HEIGHT + size::GUTTER / 2.0)
        .px(size::GUTTER)
        .radius(size::RADIUS)
        .center()
        .fill(if on {
            tokens::color(p.raised)
        } else {
            rune::Color::TRANSPARENT
        })
        .border(
            size::HAIRLINE,
            tokens::color(if on { p.accent } else { p.line }),
        )
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().toggle_status(status))
        .child(
            text(name)
                .font(tokens::small())
                .color(tokens::color(if on {
                    p.text_primary
                } else {
                    p.text_muted
                }))
                .nowrap(),
        )
}

/// The tabs: "All" and "Needs you", each with its count. An unknown list shows
/// the model's unknown mark, never a zero.
pub fn tabs<S: Host>(m: &ShellModel, view: &SidebarView) -> El {
    row()
        .key(keys::TABS)
        .role("tablist")
        .w_full()
        .gap(size::GUTTER)
        .children(SidebarTab::ALL.map(|tab| one::<S>(m, view, tab)))
}

fn one<S: Host>(m: &ShellModel, view: &SidebarView, tab: SidebarTab) -> El {
    let p = tokens::palette();
    let selected = m.filter.tab == tab;
    let name = strings::sidebar_tab_label(tab);
    let count = view.tab_count_text(tab);
    let ink = if selected {
        p.text_primary
    } else {
        p.text_muted
    };
    let mut tab_el = row()
        .key(keys::tab(tab))
        .role("tab")
        .label(name)
        .checked(selected)
        // A tab says it is the selected one (the tree's `selected`); the tabs
        // are separate Tab stops in the model's order, not a roving group.
        .focus_selected(selected)
        .focusable(true)
        .tab_index(focus::tab_index(m, &Stop::Sidebar(SidebarStop::Tab(tab))))
        .h(size::ROW_HEIGHT)
        .px(size::GUTTER)
        .gap(size::GUTTER / 2.0)
        .items_center()
        .border_sides(
            [
                0.0,
                0.0,
                if selected { size::HAIRLINE * 2.0 } else { 0.0 },
                0.0,
            ],
            tokens::color(p.accent),
        )
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().set_tab(tab))
        .child(
            text(name)
                .font(if selected {
                    tokens::body_medium()
                } else {
                    tokens::body()
                })
                .color(tokens::color(ink))
                .nowrap()
                .a11y_hidden(),
        );
    if let Some(count) = count {
        tab_el = tab_el.description(count.clone()).child(
            text(count)
                .font(tokens::caption())
                .color(tokens::color(p.text_faint))
                .nowrap()
                .a11y_hidden(),
        );
    }
    tab_el
}
