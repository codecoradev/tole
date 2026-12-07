//! The Skills and Connected tools page (boards S7 and S8, F3.7): two tabs, each
//! drawn from the model's [`SkillsPane`](tole_desktop_model::SkillsPane) as the
//! shell's [`SkillsUi`] holds it. Read-only, as the model is: there is no
//! press that approves a skill, archives one or trusts a tool. That is a
//! terminal command (`tole skills approve`, `tole plugin approve`) and the page
//! says so; Tole itself can never do it. The one extra press is "Copy the
//! command" ([`parts::copy_row`]): it puts the command that starts the owner's
//! review on the clipboard and nothing else.
//!
//! What a tab shows is the model's decision (`SkillsPageState::body`,
//! `tab_badge`, `skills_inbox_is_empty`, `no_connected_tools`): a tab that was
//! not read, is being read or failed shows that, never rows and never an empty
//! list, and a partial answer is never read as "nothing is waiting". This
//! module draws what it is told. Everything that comes from outside (a skill's
//! or tool's name, a draft's words, a server's notes) has been cleaned and cut
//! by the model (`plain::printable`) before it reaches here.
//!
//! One file per part: [`keys`] (the key of every element), [`state`] (what the
//! page holds, the presses it records), [`parts`] (a card, a tag, a heading,
//! the failure and the partial note), [`skill_list`] (the Skills tab),
//! [`tools`] (the Connected tools tab), [`scenes`] (one scene per state).

pub mod keys;
mod parts;
pub mod scenes;
mod skill_list;
mod state;
mod tools;

use rune::{col, el, row, text, El, ScrollSpec};
use tole_desktop_model::strings::skills as words;
use tole_desktop_model::tokens::{font, size};
use tole_desktop_model::{FocusTarget, SkillsBody, SkillsPageState, Tab};

use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

pub use state::SkillsUi;

/// The page: heading, the tabs and Refresh, the tab's body and the footnote.
pub fn page<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let pane = &m.skills.pane;
    let page = &pane.page;
    let subtitle = match page.tab {
        Tab::Skills => words::SKILLS_SUBTITLE,
        Tab::ConnectedTools => words::TOOLS_SUBTITLE,
    };
    col()
        .key(keys::PAGE)
        .w_full()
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
                    text(words::TITLE)
                        .key(keys::TITLE)
                        .role("heading")
                        .level(2)
                        .font(rune::TextStyle::new(font::TITLE, tokens::MEDIUM))
                        .color(tokens::color(p.text_primary)),
                )
                .child(
                    text(subtitle)
                        .font(tokens::body())
                        .color(tokens::color(p.text_muted))
                        .min_w(0.0),
                )
                .child(toolbar::<S>(m))
                .child(body::<S>(m, pane.call_out(page.tab), page))
                .child(footnote(page)),
        )
}

/// The tabs, left to right, and Refresh at the right.
fn toolbar<S: Host>(m: &Build) -> El {
    row()
        .w_full()
        .items_center()
        .gap(size::GUTTER)
        .child(
            row()
                .key(keys::TABS)
                .role("tablist")
                .label(words::TITLE)
                .gap(size::ROW_GAP)
                .children(Tab::ALL.map(|t| tab_button::<S>(m, t))),
        )
        .child(el().grow(1.0))
        .child(refresh::<S>(m))
}

/// A tab, named with the number that waits there: nothing for a real zero, the
/// unknown mark while it cannot be said (the model's `tab_label`).
fn tab_button<S: Host>(m: &Build, tab: Tab) -> El {
    let p = tokens::palette();
    let page = &m.skills.pane.page;
    let selected = page.tab == tab;
    let name = words::tab_label(tab, page.tab_badge(tab));
    el().key(keys::tab(tab))
        .role("tab")
        .label(name.clone())
        .checked(selected)
        .focus_selected(selected)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Page(FocusTarget::SkillsTab(tab))))
        .h(size::ROW_HEIGHT)
        .px(size::PADDING)
        .radius(size::RADIUS)
        .center()
        .fill(if selected {
            tokens::color(p.raised)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().select_skills_tab(tab))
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

/// Refresh: asks the app to read both routes now. While a call is out it says
/// so and is still a button (a second press is still one request).
fn refresh<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let busy = m.skills.pane.refreshing();
    let name = if busy {
        words::REFRESHING
    } else {
        words::REFRESH
    };
    el().key(keys::REFRESH)
        .role("button")
        .label(name)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Page(FocusTarget::SkillsRefresh)))
        .h(size::ROW_HEIGHT)
        .min_w(size::BUTTON_MIN_WIDTH)
        .px(size::PADDING)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .center()
        .hover_fill(tokens::color(p.raised))
        .on_press(|s: &mut S| s.shell_mut().request_skills_refresh())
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

/// The rows of the tab, or what stands in their place.
fn body<S: Host>(m: &Build, call_out: bool, page: &SkillsPageState) -> El {
    let shown = match page.body(page.tab, call_out) {
        SkillsBody::NotLoaded => parts::plain(words::NOT_LOADED),
        SkillsBody::Loading => parts::plain(words::LOADING),
        SkillsBody::Failed(why) => parts::failure(words::LOAD_FAILED, &why),
        SkillsBody::Rows => rows::<S>(m, page),
    };
    col().key(keys::BODY).w_full().child(shown)
}

/// The tab's answer: the notes of a partial read first, so no list below them
/// reads as complete.
fn rows<S: Host>(m: &Build, page: &SkillsPageState) -> El {
    let notes = match page.tab {
        Tab::Skills => &page.skills.notes,
        Tab::ConnectedTools => &page.tools_notes,
    };
    let list = match page.tab {
        Tab::Skills => skill_list::groups::<S>(m, page),
        Tab::ConnectedTools => tools::cards::<S>(m, page),
    };
    col()
        .w_full()
        .gap(size::GUTTER)
        .children(parts::partial(words::PARTIAL, notes))
        .child(list)
}

/// What the owner has to do elsewhere, and what Tole can never do.
fn footnote(page: &SkillsPageState) -> El {
    let (owner, hints) = match page.tab {
        Tab::Skills => (
            words::OWNER_ONLY_SKILLS,
            words::skills_hints(&page.skills.review),
        ),
        Tab::ConnectedTools => (words::OWNER_ONLY_TOOLS, vec![words::HINT_TOOLS]),
    };
    col()
        .key(keys::FOOTNOTE)
        .w_full()
        .gap(size::ROW_GAP)
        .child(parts::caption(owner))
        .children(hints.into_iter().map(parts::caption))
}
