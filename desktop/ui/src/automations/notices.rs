//! The lines of the page that are not the table: what stands where the table
//! would be, the warnings under it and the button that dismisses the one about
//! the last press.

use rune::{col, row, text, El};
use tole_desktop_model::strings::automations as words;
use tole_desktop_model::tokens::{size, tint};
use tole_desktop_model::{AutomationsStop, Load};

use super::keys;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The line that stands where the table would be: checking, could not read,
/// or the empty list, with the server's own words under a failure. A
/// `status`, so a reader hears it when the answer comes.
pub fn stand_in(words: &'static str, load: &Load) -> El {
    let p = tokens::palette();
    let why = match load {
        Load::Failed(why) => Some(why.clone()),
        _ => None,
    };
    let mut line = col()
        .key(keys::STAND_IN)
        .role("status")
        .label(words)
        .w_full()
        .gap(size::ROW_GAP)
        .py(size::PADDING)
        .child(
            text(words)
                .font(tokens::body())
                .color(tokens::color(p.text_faint))
                .a11y_hidden(),
        );
    if let Some(why) = why {
        // Read after the name, as the server's reason for it.
        line = line.description(why.clone()).child(
            text(why)
                .font(tokens::small())
                .color(tokens::color(p.text_faint))
                .a11y_hidden(),
        );
    }
    line
}

/// A line of warning, with a button when there is one.
pub fn notice(key: String, words: String, button: Option<El>) -> El {
    let p = tokens::palette();
    let mut line = row()
        .key(key)
        .role("status")
        .label(words.clone())
        .w_full()
        .px(size::GUTTER)
        .py(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(tint::WARNING_LINE))
        .fill(tokens::color(tint::WARNING))
        .child(
            text(words)
                .font(tokens::small())
                .color(tokens::color(p.amber))
                .grow(1.0)
                .min_w(0.0)
                .a11y_hidden(),
        );
    if let Some(button) = button {
        line = line.child(button);
    }
    line
}

/// The button that dismisses the notice about the last press.
pub fn dismiss<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    row()
        .key(keys::DISMISS)
        .role("button")
        .label(words::DISMISS)
        .focusable(true)
        .press_on_return()
        .tab_index(m.tab_index(&Stop::Automation(AutomationsStop::DismissNotice)))
        .px(size::GUTTER)
        .py(size::ROW_GAP)
        .radius(size::RADIUS)
        .center()
        .hover_fill(tokens::color(tint::WARNING_LINE))
        .on_press(|s: &mut S| s.shell_mut().automations_dismiss())
        .child(
            text(words::DISMISS)
                .font(tokens::body_medium())
                .color(tokens::color(p.amber))
                .nowrap()
                .a11y_hidden(),
        )
}
