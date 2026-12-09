//! What a tab shows under the head: one line for a state with no rows (not
//! read, reading, failed, unavailable, empty), or the rows with the notes that
//! say they may be old or not all of them (stale, partial).

use rune::{col, text, El, ScrollSpec};
use tole_desktop_model::strings::{self, done, panel as words};
use tole_desktop_model::task::{PanelBody, PanelTab};
use tole_desktop_model::tokens::size;

use super::{files, keys, lists, usage};
use crate::build::Build;
use crate::model::Host;
use crate::task::page::TaskPane;
use crate::tokens;

/// A line that stands for the whole tab: a status, never a blank.
fn state(said: impl Into<String>, danger: bool) -> El {
    let p = tokens::palette();
    let said = said.into();
    text(said.clone())
        .key(keys::PANEL_STATE)
        .role("status")
        .label(said)
        .font(tokens::body())
        .color(tokens::color(if danger { p.danger } else { p.text_muted }))
        .wrap()
        .min_w(0.0)
}

/// A quiet note over or under the rows.
fn note(key: &'static str, said: String, amber: bool) -> El {
    let p = tokens::palette();
    text(said.clone())
        .key(key)
        .role("status")
        .label(said)
        .font(tokens::small())
        .color(tokens::color(if amber { p.amber } else { p.text_faint }))
        .wrap()
        .min_w(0.0)
}

/// The words of a tab with no rows to draw, from the model's state.
fn line_for(pane: &TaskPane, tab: PanelTab, body: &PanelBody) -> El {
    match body {
        PanelBody::NotRead => state(words::NOT_READ, false),
        PanelBody::Reading => state(words::READING, false),
        PanelBody::Failed(why) => state(format!("{}{why}", words::FAILED_PREFIX), true),
        PanelBody::Unavailable => state(
            match tab {
                PanelTab::Files => words::FILES_UNAVAILABLE,
                _ => words::NOT_AVAILABLE,
            },
            false,
        ),
        PanelBody::Empty if tab == PanelTab::Files && !pane.panel.files_search().is_empty() => {
            state(words::NO_MATCH, false)
        }
        PanelBody::Empty if tab == PanelTab::Files && pane.panel.files_derived() => {
            state(done::FILES_EMPTY, false)
        }
        _ => state(strings::PANEL_EMPTY, false),
    }
}

/// The body of the selected tab of task `id`.
pub fn body<S: Host>(m: &Build, id: &str, pane: &TaskPane) -> El {
    let panel = &pane.panel;
    let tab = panel.selected();
    let state_of = panel.body(tab, false);
    let mut inner = col()
        .key(keys::PANEL_BODY)
        .w_full()
        .px(size::PADDING)
        .py(size::GUTTER)
        .gap(size::GUTTER);
    // "Open the folder" is the first thing of the Files tab, whatever it lists.
    if tab == PanelTab::Files {
        inner = inner.children(files::folder::<S>(m, id, pane));
    }
    // The search box and the sort stay while a search matches nothing, so it
    // can be cleared.
    if panel.files_controls() {
        inner = inner.child(files::controls::<S>(m, id, pane));
    }
    if let Some(why) = panel.stale(tab) {
        let tole_desktop_model::task::StaleWhy::Failed(_) = why;
        inner = inner.child(note(keys::PANEL_STALE, words::STALE.to_owned(), true));
    }
    inner = match state_of {
        PanelBody::Rows => match tab {
            PanelTab::Files => files::rows(inner, pane),
            PanelTab::Changes => lists::changes(inner, pane),
            PanelTab::History => lists::history(inner, pane),
            PanelTab::Usage => usage::lines(inner, pane),
        },
        other => inner.child(line_for(pane, tab, &other)),
    };
    if let Some(why) = panel.partial(tab) {
        inner = inner.child(note(keys::PANEL_PARTIAL, words::partial_text(why), false));
    }
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(inner)
}
