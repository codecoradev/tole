//! The Settings pages (boards S9 Safety, S10 General and S16 Helpers, and the
//! Usage and Advanced groups, issue #1035): a navigation of five groups and the
//! page of the one shown, drawn from the model's
//! [`SettingsState`](tole_desktop_model::settings::SettingsState) as the
//! shell's [`SettingsUi`] holds it.
//!
//! Read-only, as the serve is: there is no control that changes a setting, no
//! draft and no "Save". A setting this window cannot change is drawn as a
//! value with the words for where it is changed, a setting that would weaken
//! safety is never offered, and a value the serve did not give is drawn as not
//! read, reading, failed or not offered, never as a guess. Everything that
//! came from the serve was cleaned, cut and, if it looked like a credential,
//! hidden by the model before it reached here.
//!
//! One file per part: [`keys`] (the key of every element), [`state`] (what the
//! shell holds, the presses it records), [`nav`] (the column of groups),
//! [`cards`] (a card of rows), [`helpers`] (the Helpers group), [`scenes`] (one
//! scene per state).

mod cards;
mod helpers;
pub mod keys;
mod nav;
pub mod scenes;
mod state;

use rune::{col, row, text, El, ScrollSpec};
use tole_desktop_model::settings::Around;
use tole_desktop_model::settings::Group;
use tole_desktop_model::tokens::{font, size};
use tole_desktop_model::ShellState;

use crate::build::Build;
use crate::model::Host;
use crate::tokens;

pub use state::SettingsUi;

/// The page: the navigation, then the group's page.
pub fn page<S: Host>(m: &Build) -> El {
    let group = m.settings.page.group();
    row()
        .key(keys::PAGE)
        .w_full()
        .h_full()
        .child(nav::nav::<S>(m))
        .child(if group == Group::Helpers {
            helpers::page::<S>(m)
        } else {
            content(m, group)
        })
}

/// A group that is cards: the title, the line under it and the cards.
fn content(m: &Build, group: Group) -> El {
    let p = tokens::palette();
    let state = &m.settings.page;
    let shell: &ShellState = &m.state;
    let cards = state.cards(
        group,
        Around {
            shell,
            usage: m.usage,
        },
    );
    col()
        .key(keys::CONTENT)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .max_w(size::PAGE_MAX_WIDTH)
                .px(size::PADDING)
                .py(size::PADDING)
                .gap(size::PADDING)
                .child(
                    text(group.label())
                        .key(keys::TITLE)
                        .role("heading")
                        .level(2)
                        .font(rune::TextStyle::new(font::TITLE, tokens::MEDIUM))
                        .color(tokens::color(p.text_primary)),
                )
                .child(
                    text(group.subtitle())
                        .font(tokens::body())
                        .color(tokens::color(p.text_muted))
                        .min_w(0.0),
                )
                .child(cards::column(&cards, keys::card, keys::card_row)),
        )
}
