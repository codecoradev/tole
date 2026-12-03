//! The notice line, drawn: a dot in the tone, the model's words and, when the
//! failure calls for one, its button.

use rune::{el, row, text, El};
use tole_desktop_model::tokens::size;

use super::data::Notice;
use crate::focus::{self, Stop};
use crate::model::{Host, ShellModel};
use crate::{keys, tokens};

/// The line above the page while the serve is not ready; `None` when it is
/// (the connection ring says so), and for a window with no serve behind it.
pub fn line<S: Host>(m: &ShellModel) -> Option<El> {
    let notice = m.notice()?;
    let p = tokens::palette();
    let words = notice.text.clone();
    let mut line = row()
        .key(keys::NOTICE)
        .role("status")
        .label(words.clone())
        .w_full()
        .px(size::PADDING)
        .py(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .fill(tokens::color(p.panel))
        .border_sides([0.0, 0.0, size::HAIRLINE, 0.0], tokens::color(p.line))
        .child(
            el().a11y_hidden()
                .size(size::DOT, size::DOT)
                .radius(size::DOT)
                .fill(tokens::tone(notice.tone)),
        )
        .child(
            text(words)
                .key(keys::NOTICE_TEXT)
                .font(tokens::body())
                .color(tokens::color(p.text_primary))
                .grow(1.0)
                .min_w(0.0)
                .a11y_hidden(),
        );
    if let Some(button) = button::<S>(m, &notice) {
        line = line.child(button);
    }
    Some(line)
}

/// "Try again" or "Restart Tole": the one the model calls for. It is a Tab
/// stop while it is there (see `focus::Stop::Notice`).
fn button<S: Host>(m: &ShellModel, notice: &Notice) -> Option<El> {
    let offer = notice.offer?;
    let p = tokens::palette();
    let action = offer.action;
    Some(
        el().key(keys::NOTICE_ACTION)
            .role("button")
            .label(offer.label)
            .focusable(true)
            .tab_index(focus::tab_index(m, &Stop::Notice))
            .h(size::ROW_HEIGHT)
            .px(size::PADDING)
            .radius(size::RADIUS)
            .center()
            .fill(tokens::color(p.accent))
            .on_press(move |s: &mut S| s.shell_mut().press_owner_action(action))
            .child(
                text(offer.label)
                    .font(tokens::body_medium())
                    .color(tokens::color(p.background))
                    .nowrap()
                    .a11y_hidden(),
            ),
    )
}
