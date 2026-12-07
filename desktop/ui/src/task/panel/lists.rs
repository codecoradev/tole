//! The rows of the Changes and History tabs, and the line every list shares.

use rune::{col, row, text, El};
use tole_desktop_model::strings::panel as words;
use tole_desktop_model::task::PanelTab;
use tole_desktop_model::tokens::size;

use super::keys;
use crate::task::page::TaskPane;
use crate::tokens;

/// The summary above a list ("3 changed files").
pub fn summary(said: String) -> El {
    let p = tokens::palette();
    text(said.clone())
        .key(keys::PANEL_SUMMARY)
        .role("status")
        .label(said)
        .font(tokens::small())
        .color(tokens::color(p.text_muted))
        .nowrap()
}

/// One row: a name that gives way (cut with an ellipsis) and, at the right, a
/// tag that does not. Keyed by its place, never by its words.
pub fn line(at: usize, name: &str, tag: Option<&str>) -> El {
    let p = tokens::palette();
    let label = match tag {
        Some(tag) => format!("{name}, {tag}"),
        None => name.to_owned(),
    };
    let mut line = row()
        .key(keys::panel_row(at))
        .role("listitem")
        .label(label)
        .w_full()
        .h(size::PANEL_ROW_HEIGHT)
        .gap(size::GUTTER)
        .items_center()
        .child(
            text(name.to_owned())
                .key(keys::panel_row_name(at))
                .font(tokens::body())
                .color(tokens::color(p.text_primary))
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        );
    if let Some(tag) = tag {
        line = line.child(
            text(tag.to_owned())
                .key(keys::panel_row_tag(at))
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .nowrap()
                .a11y_hidden(),
        );
    }
    line
}

/// The changed files, the latest first, each with what was done to it, and the
/// line about changes that are not file edits.
pub fn changes(inner: El, pane: &TaskPane) -> El {
    let panel = &pane.panel;
    let mut inner = inner.child(summary(panel.changes_summary()));
    // No file edits, only changes by programs: the count below is the whole
    // tab, not an empty list over it.
    if !panel.changes().is_empty() {
        inner = inner.child(
            col()
                .role("list")
                .label(PanelTab::Changes.label())
                .w_full()
                .children(
                    panel
                        .changes()
                        .iter()
                        .enumerate()
                        .map(|(at, c)| line(at, &c.path, Some(&c.action))),
                ),
        );
    }
    match panel.changes_other() {
        0 => inner,
        n => {
            let p = tokens::palette();
            let said = words::changes_other_text(n);
            inner.child(
                text(said.clone())
                    .key(keys::PANEL_NOTE)
                    .role("status")
                    .label(said)
                    .font(tokens::small())
                    .color(tokens::color(p.text_faint))
                    .wrap()
                    .min_w(0.0),
            )
        }
    }
}

/// The owner's prompts, oldest first.
pub fn history(inner: El, pane: &TaskPane) -> El {
    let panel = &pane.panel;
    let list = col()
        .role("list")
        .label(PanelTab::History.label())
        .w_full()
        .children(
            panel
                .history()
                .iter()
                .enumerate()
                .map(|(at, h)| line(at, &h.text, None)),
        );
    inner.child(summary(panel.history_summary())).child(list)
}
