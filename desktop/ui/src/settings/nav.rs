//! The navigation column of the Settings: the title, the five groups and
//! "Read again".

use rune::{col, el, text, El};
use tole_desktop_model::settings::{Group, SettingsStop};
use tole_desktop_model::strings::settings as words;
use tole_desktop_model::tokens::size;

use super::keys;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The column, as wide as the model's label width plus a gutter on each side.
pub fn nav<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    col()
        .w(size::LABEL_WIDTH + size::PADDING * 3.0)
        .h_full()
        .px(size::GUTTER)
        .py(size::PADDING)
        .gap(size::GUTTER)
        .border_sides([0.0, 0.0, 0.0, size::HAIRLINE], tokens::color(p.line))
        .child(
            text(words::TITLE)
                .key(keys::NAV_TITLE)
                .font(tokens::card_title())
                .color(tokens::color(p.text_primary))
                .px(size::GUTTER)
                .pb(size::GUTTER)
                .a11y_hidden(),
        )
        .child(
            col()
                .key(keys::NAV)
                .role("tablist")
                .label(words::NAV_LABEL)
                .w_full()
                .gap(size::ROW_GAP)
                .children(Group::ALL.map(|g| entry::<S>(m, g))),
        )
        .child(el().grow(1.0))
        .child(refresh::<S>(m))
}

/// One group: a tab that shows its page.
fn entry<S: Host>(m: &Build, group: Group) -> El {
    let p = tokens::palette();
    let selected = m.settings.page.group() == group;
    let name = group.label();
    el().key(keys::group(group))
        .role("tab")
        .label(name)
        .checked(selected)
        .focus_selected(selected)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Settings(SettingsStop::Group(group))))
        .w_full()
        .h(size::ROW_HEIGHT)
        .px(size::GUTTER)
        .radius(size::RADIUS)
        .items_center()
        .fill(if selected {
            tokens::color(p.raised)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().select_settings_group(group))
        .child(
            text(name)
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

/// "Read again": the only press that reaches the app. While a read is out it
/// says so and is still a button (a second press is still one request).
fn refresh<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let busy = m.settings.page.is_reading();
    let name = if busy {
        words::REFRESHING
    } else {
        words::REFRESH
    };
    el().key(keys::REFRESH)
        .role("button")
        .label(name)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Settings(SettingsStop::Refresh)))
        .w_full()
        .h(size::ROW_HEIGHT)
        .px(size::PADDING)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .center()
        .hover_fill(tokens::color(p.raised))
        .on_press(|s: &mut S| s.shell_mut().request_settings_refresh())
        .child(
            text(name)
                .font(tokens::body())
                .color(tokens::color(if busy {
                    p.text_faint
                } else {
                    p.text_secondary
                }))
                .nowrap()
                .a11y_hidden(),
        )
}
