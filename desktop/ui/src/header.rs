//! The header: the sidebar toggle and the page's name (shell reference
//! section 5; the section name always heads the page, owner decision of
//! 2026-12-03).
//!
//! The name is the model's breadcrumb (`ShellState::breadcrumb`: the app, then
//! the selected folder or the section); its last part is the page heading. The
//! connection indicator is not here any more: it is the rail's ring.

use rune::{el, row, text, El};
use tole_desktop_model::strings;
use tole_desktop_model::tokens::size;
use tole_desktop_model::Action;

use crate::focus::{self, Stop};
use crate::model::{Host, ShellModel};
use crate::{keys, tokens};

/// The header strip, `size::TOPBAR_HEIGHT` high.
pub fn header<S: Host>(m: &ShellModel) -> El {
    let p = tokens::palette();
    row()
        .key(keys::HEADER)
        .role("banner")
        .label(strings::APP_NAME)
        .w_full()
        .h(size::TOPBAR_HEIGHT)
        .px(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .border_sides([0.0, 0.0, size::HAIRLINE, 0.0], tokens::color(p.line))
        .child(toggle::<S>(m))
        .child(breadcrumb(m))
}

/// The toggle: an icon drawn from boxes, named by what a press does.
fn toggle<S: Host>(m: &ShellModel) -> El {
    let p = tokens::palette();
    let label = m.state.sidebar_toggle_label();
    let edge = tokens::color(p.text_muted);
    let glyph = el()
        .a11y_hidden()
        .size(size::ICON, size::ICON)
        .radius(size::RADIUS / 2.0)
        .border(size::HAIRLINE, edge)
        .child(
            el().w(size::ICON / 3.0)
                .h_full()
                .border_sides([0.0, size::HAIRLINE, 0.0, 0.0], edge),
        );
    el().key(keys::SIDEBAR_TOGGLE)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .tab_index(focus::tab_index(m, &Stop::Toggle))
        .size(
            size::ROW_HEIGHT - size::GUTTER,
            size::ROW_HEIGHT - size::GUTTER,
        )
        .radius(size::RADIUS)
        .center()
        .hover_fill(tokens::color(p.raised))
        .on_press(|s: &mut S| s.shell_mut().dispatch(Action::ToggleSidebar))
        .child(glyph)
}

/// The app and the page: the last part is the heading, cut when too long.
fn breadcrumb(m: &ShellModel) -> El {
    let p = tokens::palette();
    let crumbs = m.state.breadcrumb();
    let last = crumbs.len().saturating_sub(1);
    let mut line = row()
        .key(keys::BREADCRUMB)
        .grow(1.0)
        .min_w(0.0)
        .gap(size::GUTTER)
        .items_center();
    for (i, crumb) in crumbs.into_iter().enumerate() {
        if i > 0 {
            line = line.child(
                text(strings::BREADCRUMB_SEPARATOR)
                    .font(tokens::body())
                    .color(tokens::color(p.text_faint))
                    .a11y_hidden(),
            );
        }
        line = line.child(if i == last {
            text(crumb)
                .key(keys::PAGE_TITLE)
                .role("heading")
                .level(1)
                .font(tokens::body_medium())
                .color(tokens::color(p.text_primary))
                .min_w(0.0)
                .truncate()
        } else {
            text(crumb)
                .font(tokens::body())
                .color(tokens::color(p.text_secondary))
                .nowrap()
        });
    }
    line
}
