//! The bottom group of the rail: the connection ring and the usage gauge
//! (owner decision of 2026-12-03: no credit counter, no store).
//!
//! The ring is `ShellState::connection_indicator`: its colour is the status
//! tone (a preview is neutral, a remote server never good), and its name is
//! the target and the status in words, so colour is never the only signal.
//! The gauge is drawn only when the model has a usage to show
//! (`PanelUsage::context_text`); an unknown usage draws no gauge at all, never
//! one at zero. Neither is a stop: the model's focus order has no stop for
//! them, and a status indicator is not a control.

use rune::{col, el, icon, El};
use tole_desktop_model::strings;
use tole_desktop_model::task::PanelUsage;
use tole_desktop_model::tokens::size;

use crate::build::Build;
use crate::focus::Stop;
use crate::model::{Host, ShellModel};
use crate::{icons, keys, tokens};

/// The Settings button, the ring, and the gauge under it when there is one.
pub fn group<S: Host>(m: &Build) -> El {
    let mut group = col()
        .w_full()
        .items_center()
        .gap(size::GUTTER)
        .child(gear::<S>(m))
        .child(ring(m));
    if let Some(usage) = m.usage.as_ref().and_then(gauge) {
        group = group.child(usage);
    }
    group
}

/// The Settings button: a stop of the rail, checked while the Settings are
/// open; one press opens them or gives the area back.
fn gear<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let open = m.settings_open();
    el().key(crate::settings::keys::OPEN)
        .role("button")
        .label(strings::settings::OPEN)
        .checked(open)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::SettingsGear))
        .help(strings::settings::OPEN)
        .size(tokens::rail_tile(), tokens::rail_tile())
        .radius(size::RADIUS)
        .center()
        .fill(if open {
            tokens::color(p.raised)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().toggle_settings())
        .child(
            icon(icons::gear(), tokens::rail_icon())
                .color(tokens::color(if open {
                    p.text_primary
                } else {
                    p.text_muted
                }))
                .a11y_hidden(),
        )
}

/// The connection ring: a circle in the status colour around a dot.
fn ring(m: &ShellModel) -> El {
    let p = tokens::palette();
    let indicator = m.state.connection_indicator();
    let colour = tokens::tone(indicator.tone);
    let name = format!("{}, {}", indicator.target, indicator.status);
    el().key(keys::RING)
        .role("status")
        .label(name.clone())
        .help(name)
        .size(tokens::ring(), tokens::ring())
        .radius(tokens::ring())
        .border(size::HAIRLINE * 2.0, colour)
        .fill(tokens::color(p.panel))
        .center()
        .child(
            el().a11y_hidden()
                .size(size::DOT, size::DOT)
                .radius(size::DOT)
                .fill(colour),
        )
}

/// The usage gauge, a bar with the model's words; `None` when the usage's
/// share is unknown.
fn gauge(usage: &PanelUsage) -> Option<El> {
    let p = tokens::palette();
    let permille = usage.context_permille?;
    let words = usage.context_text()?;
    let width = tokens::rail_tile();
    let filled = width * f32::from(permille.min(1000)) / 1000.0;
    Some(
        el().key(keys::GAUGE)
            .role("progressbar")
            .label(words.clone())
            .help(words)
            .range_value(f64::from(permille.min(1000)) / 10.0, 0.0, 100.0)
            .w(width)
            .h(size::DOT)
            .radius(size::DOT)
            .fill(tokens::color(p.line))
            .child(
                el().a11y_hidden()
                    .w(filled)
                    .h(size::DOT)
                    .radius(size::DOT)
                    .fill(tokens::color(p.accent)),
            ),
    )
}
