//! The composer card of the home page: the folder chip, the box, the hint and
//! Start (board S2).

use rune::{auto_grow, col, edit_access, el, row, text, text_input, El, Tx};
use tole_desktop_model::strings::home as words;
use tole_desktop_model::task::COMPOSER_LINES;
use tole_desktop_model::tokens::{font, size};
use tole_desktop_model::{folder_chip_name, start_button, HomeStop, StartButton};

use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::{keys, tokens};

/// The folder the task will work in, as a label in the card (the chips above
/// the card are how it is chosen).
fn chip(m: &Build) -> El {
    let p = tokens::palette();
    let name = folder_chip_name(&m.state);
    row()
        .key(keys::HOME_CHIP)
        .role("group")
        .label(words::folder_chip_label(&name))
        .h(size::TAG_HEIGHT + size::GUTTER)
        .max_w(size::CHIP_MAX_WIDTH)
        .px(size::GUTTER)
        .items_center()
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .child(
            text(name)
                .font(tokens::small())
                .color(tokens::color(p.text_secondary))
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
}

/// Start: a control only while the model says it is one.
fn start<S: Host>(m: &Build, can_start: bool) -> El {
    let p = tokens::palette();
    let state = start_button(can_start, m.starting());
    let label = if state == StartButton::Starting {
        words::STARTING
    } else {
        words::START
    };
    let button = el()
        .key(keys::HOME_START)
        .role("button")
        .label(label)
        .h(size::ROW_HEIGHT)
        .px(size::PADDING)
        .radius(size::RADIUS)
        .center();
    let said = |ink| {
        text(label)
            .font(tokens::body_medium())
            .color(tokens::color(ink))
            .a11y_hidden()
    };
    if state == StartButton::Ready {
        button
            .focusable(true)
            .tab_index(m.tab_index(&Stop::Home(HomeStop::Start)))
            .fill(tokens::color(p.accent))
            .on_press(|s: &mut S| s.shell_mut().request_start())
            .child(said(p.background))
    } else {
        button
            .disabled(true)
            .fill(tokens::color(p.raised))
            .child(said(p.text_faint))
    }
}

/// The card: the chip, the box that grows with its words, the hint, Start.
pub fn composer<S: Host>(m: &Build, can_start: bool) -> El {
    let p = tokens::palette();
    let input = text_input(&m.home.words, tokens::body().lh(font::BODY * font::LINE))
        .key(keys::HOME_INPUT)
        .label(words::COMPOSER_LABEL)
        .placeholder(words::COMPOSER_PLACEHOLDER, tokens::color(p.text_faint))
        .color(tokens::color(p.text_primary))
        .tab_index(m.tab_index(&Stop::Home(HomeStop::Composer)))
        .on_edit(edit_access(|s: &mut S| &mut s.shell_mut().home.words))
        .on_submit(|s: &mut S, _: &mut Tx| s.shell_mut().submit_home())
        .w_full();
    col()
        .key(keys::HOME_COMPOSER)
        .w_full()
        .gap(size::ROW_GAP)
        .px(size::BUBBLE_PAD_X)
        .py(size::GUTTER)
        .radius(size::BUBBLE_RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .fill(tokens::color(p.panel))
        .child(chip(m))
        .child(auto_grow(input, COMPOSER_LINES.0, COMPOSER_LINES.1))
        .child(
            row()
                .w_full()
                .items_center()
                .justify_end()
                .gap(size::GUTTER)
                .child(
                    text(words::KEYS_HINT)
                        .key(keys::HOME_KEYS)
                        .font(tokens::small())
                        .color(tokens::color(p.text_faint))
                        .a11y_hidden(),
                )
                .child(start::<S>(m, can_start)),
        )
}
