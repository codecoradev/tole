//! The on/off switch of a row.

use rune::{el, El};
use tole_desktop_model::tokens::size;
use tole_desktop_model::{AutomationRow, AutomationsStop, Switch};

use super::keys;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The switch of the row at `at`: a track and a knob, a `switch` in the tree
/// named by the automation (`AutomationRow::name`, which the model never
/// leaves empty). It shows the state the serve last reported; while
/// its call is out it is dimmed and `busy`, and it changes only when the serve
/// answers. A press sends the row's exact id (`ShellModel::automations_switch`).
pub fn switch<S: Host>(m: &Build, at: usize, row: &AutomationRow, busy: bool) -> El {
    let p = tokens::palette();
    let on = row.switch == Switch::On;
    let id = row.id.clone();
    let track = el()
        .key(keys::switch(at))
        .role("switch")
        .label(row.name.clone())
        .checked(on)
        .busy(busy)
        .focusable(true)
        .press_on_return()
        .tab_index(m.tab_index(&Stop::Automation(AutomationsStop::Switch(id.clone()))))
        .size(size::SWITCH_WIDTH, size::SWITCH_HEIGHT)
        .px(size::ROW_GAP)
        .radius(size::SWITCH_HEIGHT)
        .items_center()
        .fill(tokens::color(if on { p.accent } else { p.line }))
        .on_press(move |s: &mut S| s.shell_mut().automations_switch(&id))
        .child(
            el().a11y_hidden()
                .size(size::SWITCH_KNOB, size::SWITCH_KNOB)
                .radius(size::SWITCH_KNOB)
                .fill(tokens::color(p.text_primary)),
        );
    let track = if on {
        track.justify_end()
    } else {
        track.justify_start()
    };
    if busy {
        track.opacity(0.5)
    } else {
        track
    }
}
