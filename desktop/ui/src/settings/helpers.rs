//! The Helpers group (board S16): the list of helpers and the one picked.
//!
//! The helpers are the user config's profiles as `GET /profiles` lists them.
//! There is no "New helper" and no "Duplicate": the serve has no route that
//! writes a profile, so the page says where a helper is added instead of
//! drawing a button that does nothing. Nothing in the detail is editable: the
//! persona is its first line, the models are values, and what the helper may
//! use is a list of allow patterns, never a checkbox.

use rune::{col, el, row, text, El, ScrollSpec};
use tole_desktop_model::settings::{Cell, HelperDetail, HelperEntry, HelpersBody, SettingsStop};
use tole_desktop_model::strings::settings as words;
use tole_desktop_model::tokens::size;

use super::cards::{caption, column};
use super::keys;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The list and the detail, side by side.
pub fn page<S: Host>(m: &Build) -> El {
    let state = &m.settings.page;
    let body = state.helpers_body();
    let mut detail = col()
        .key(keys::DETAIL)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .px(size::PADDING)
        .py(size::PADDING);
    if let Some(d) = state.helper_detail() {
        detail = detail
            .scroll(ScrollSpec::default())
            .child(helper_detail(&d));
    }
    row()
        .key(keys::HELPERS)
        .w_full()
        .h_full()
        .child(list::<S>(m, &body))
        .child(detail)
}

/// The list column: the title, the entries or what stands in their place, and
/// where a helper is added.
fn list<S: Host>(m: &Build, body: &HelpersBody) -> El {
    let p = tokens::palette();
    let state = &m.settings.page;
    let mut side = col()
        .key(keys::HELPER_LIST)
        .w(size::LIST_WIDTH * 0.75)
        .h_full()
        .px(size::GUTTER)
        .py(size::PADDING)
        .gap(size::GUTTER)
        .border_sides([0.0, 0.0, 0.0, size::HAIRLINE], tokens::color(p.line))
        .child(
            text(words::HELPERS_TITLE)
                .role("heading")
                .level(2)
                .font(tokens::card_title())
                .color(tokens::color(p.text_primary))
                .px(size::GUTTER),
        );
    match body {
        HelpersBody::Standing(cell) => side = side.child(standing(cell)),
        HelpersBody::Empty => {
            side = side
                .child(standing(&Cell::Unknown(words::HELPERS_EMPTY.to_owned())))
                .child(caption(words::HELPERS_EMPTY_NOTE).px(size::GUTTER));
        }
        HelpersBody::Rows => {
            let entries = state.helper_entries();
            side = side.child(
                col()
                    .role("list")
                    .label(words::HELPER_LIST)
                    .w_full()
                    .gap(size::ROW_GAP)
                    .children(
                        entries
                            .iter()
                            .enumerate()
                            .map(|(at, e)| entry::<S>(m, at, e)),
                    ),
            );
            if state.helpers_cut() > 0 {
                side = side.child(caption(&words::more(state.helpers_cut())).px(size::GUTTER));
            }
        }
    }
    side.child(el().grow(1.0)).child(
        caption(words::HELPERS_NOTE)
            .key(keys::HELPER_NOTE)
            .px(size::GUTTER),
    )
}

/// The words that stand in for the list.
fn standing(cell: &Cell) -> El {
    let p = tokens::palette();
    text(cell.words().unwrap_or_default().to_owned())
        .key(keys::HELPER_STANDING)
        .role("status")
        .font(tokens::body())
        .color(tokens::color(p.text_faint))
        .px(size::GUTTER)
        .min_w(0.0)
}

/// An avatar: a circle with the helper's first letter.
fn avatar(initial: &str) -> El {
    let p = tokens::palette();
    el().a11y_hidden()
        .size(size::ROW_HEIGHT, size::ROW_HEIGHT)
        .radius(size::ROW_HEIGHT)
        .fill(tokens::color(p.raised))
        .center()
        .child(
            text(initial.to_owned())
                .font(tokens::body_medium())
                .color(tokens::color(p.text_primary))
                .a11y_hidden(),
        )
}

/// One helper of the list: a button that picks it. Its name is its label and
/// its first line its description, so a reader hears both once.
fn entry<S: Host>(m: &Build, at: usize, e: &HelperEntry) -> El {
    let p = tokens::palette();
    row()
        .key(keys::helper(at))
        .role("button")
        .label(e.name.clone())
        .description(e.line.clone())
        .checked(e.picked)
        .focusable(true)
        .press_on_return()
        .tab_index(m.tab_index(&Stop::Settings(SettingsStop::Helper(at))))
        .w_full()
        .min_h(size::LIST_ROW_HEIGHT)
        .px(size::GUTTER)
        .py(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .radius(size::RADIUS)
        .fill(if e.picked {
            tokens::color(p.raised)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().pick_settings_helper(at))
        .child(avatar(&e.initial))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(size::ROW_GAP)
                .child(
                    text(e.name.clone())
                        .font(tokens::body_medium())
                        .color(tokens::color(p.text_primary))
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                )
                .child(
                    text(e.line.clone())
                        .font(tokens::caption())
                        .color(tokens::color(if e.broken {
                            p.danger
                        } else {
                            p.text_faint
                        }))
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                ),
        )
}

/// The picked helper: its name and mark, then its cards.
fn helper_detail(d: &HelperDetail) -> El {
    let p = tokens::palette();
    col()
        .w_full()
        .max_w(size::PAGE_MAX_WIDTH)
        .gap(size::PADDING)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(size::GUTTER)
                .child(avatar(&d.initial))
                .child(
                    text(d.name.clone())
                        .key(keys::DETAIL_NAME)
                        .role("heading")
                        .level(2)
                        .font(tokens::card_title())
                        .color(tokens::color(p.text_primary))
                        .min_w(0.0)
                        .truncate(),
                ),
        )
        .child(column(&d.cards, keys::helper_card, keys::helper_row))
}
