//! The rail: one tile per section, then the connection ring and the usage
//! gauge (shell reference section 3.2; owner decisions of 2026-12-03,
//! docs/desktop-design.md section 0.3).
//!
//! The tiles are `Section::ALL` in order, named by `strings::section_label`.
//! A tile's count is `ShellState::badge_text`: a count above zero, the unknown
//! mark for a list that is not known, nothing otherwise, so an unknown count
//! is never drawn as a zero. A row that `Section::asks_owner` uses the
//! attention tone. The name of a tile is its section; the count is its
//! description, so a reader hears both and the name stays short. The hover
//! label is Rune's tooltip (`help`) with the same words.

mod bottom;

use rune::{col, el, icon, text, El};
use tole_desktop_model::tokens::{size, Tone};
use tole_desktop_model::{strings, Action, Section};

use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::{icons, keys, tokens};

/// The rail of the window, as wide as `tokens::rail_width`.
pub fn rail<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    col()
        .key(keys::RAIL)
        .role("navigation")
        .label(strings::APP_NAME)
        .w(tokens::rail_width())
        .h_full()
        .px(size::GUTTER)
        .py(size::GUTTER)
        .gap(size::ROW_GAP)
        .fill(tokens::color(p.background))
        .children(Section::RAIL.iter().map(|s| tile::<S>(m, *s)))
        .child(el().grow(1.0))
        .child(bottom::group(m))
}

/// One tile: the section's mark, its count, its press.
fn tile<S: Host>(m: &Build, section: Section) -> El {
    let p = tokens::palette();
    // The Settings tile is checked while the Settings are open; a section tile
    // is checked only while the Settings do not hold the area.
    let selected = if section == Section::Settings {
        m.settings_open()
    } else {
        m.state.section == section && !m.settings_open()
    };
    let name = strings::section_label(section);
    let badge = m.state.badge_text(section);
    let mark = if selected {
        p.text_primary
    } else {
        p.text_muted
    };
    let mut tile = el()
        .key(keys::section(section))
        .role("button")
        .label(name)
        .checked(selected)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Section(section)))
        .help(name)
        .size(tokens::rail_tile(), tokens::rail_tile())
        .radius(size::RADIUS)
        .center()
        .fill(if selected {
            tokens::color(p.raised)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| {
            if section == Section::Settings {
                s.shell_mut().toggle_settings();
            } else {
                s.shell_mut().dispatch(Action::SelectSection(section));
            }
        })
        .child(
            icon(icons::section(section), tokens::rail_icon())
                .color(tokens::color(mark))
                .a11y_hidden(),
        );
    if let Some(count) = badge {
        tile = tile
            .description(count.clone())
            .child(badge_pill(&count, section.asks_owner()));
    }
    tile
}

/// The count on a tile's top-right corner: a small pill. It is decoration for
/// the tree (the count is the tile's description).
fn badge_pill(count: &str, asks_owner: bool) -> El {
    let p = tokens::palette();
    let (fill, ink) = if asks_owner {
        (tokens::tone(Tone::Attention), p.background)
    } else {
        (tokens::color(p.line), p.text_secondary)
    };
    el().a11y_hidden()
        .pin(None, Some(0.0), Some(0.0), None)
        .px(size::GUTTER / 2.0)
        .h(size::TAG_HEIGHT - size::GUTTER / 2.0)
        .radius(size::TAG_HEIGHT)
        .center()
        .fill(fill)
        .child(
            text(count)
                .font(tokens::caption())
                .color(tokens::color(ink))
                .nowrap(),
        )
}
