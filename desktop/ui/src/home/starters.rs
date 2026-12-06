//! The starter cards under the composer (board S2, "Not sure where to start?").

use rune::{col, el, row, text, El};
use tole_desktop_model::strings::home as words;
use tole_desktop_model::tokens::size;
use tole_desktop_model::{starters, starters_offered, HomeStop, Starter};

use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::{keys, tokens};

/// One card: pressing it puts its words in the box.
fn card<S: Host>(m: &Build, at: usize, starter: &Starter) -> El {
    let p = tokens::palette();
    el().key(keys::home_starter(at))
        .role("button")
        .label(format!("{}. {}", starter.title, starter.blurb))
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Home(HomeStop::Starter(at))))
        .grow(1.0)
        .min_w(0.0)
        .px(size::CARD_PADDING)
        .py(size::GUTTER)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().pick_starter(at))
        .child(
            col()
                .gap(size::ROW_GAP)
                .child(
                    text(starter.title)
                        .font(tokens::body_medium())
                        .color(tokens::color(p.text_primary))
                        .a11y_hidden(),
                )
                .child(
                    text(starter.blurb)
                        .font(tokens::small())
                        .color(tokens::color(p.text_muted))
                        .wrap()
                        .a11y_hidden(),
                ),
        )
}

/// The caption and the cards, while the model offers them (the box is blank or
/// holds a card's own words); nothing otherwise.
pub fn cards<S: Host>(m: &Build) -> Option<El> {
    if !starters_offered(&m.home.words.text) {
        return None;
    }
    let p = tokens::palette();
    Some(
        col()
            .gap(size::GUTTER)
            .child(
                text(words::STARTERS_CAPTION)
                    .font(tokens::caption())
                    .color(tokens::color(p.text_faint)),
            )
            .child(
                row()
                    .key(keys::HOME_STARTERS)
                    .role("group")
                    .label(words::STARTERS_LABEL)
                    .w_full()
                    .gap(size::GUTTER)
                    .children(
                        starters()
                            .iter()
                            .enumerate()
                            .map(|(at, s)| card::<S>(m, at, s)),
                    ),
            ),
    )
}
