//! The Usage tab: what the session used, one line a figure; a figure the serve
//! did not report says so and is never drawn as zero.

use rune::{col, row, text, El};
use tole_desktop_model::strings::panel::usage_lines;
use tole_desktop_model::task::PanelTab;
use tole_desktop_model::tokens::size;

use super::keys;
use crate::task::page::TaskPane;
use crate::tokens;

/// The lines of the session's usage.
pub fn lines(inner: El, pane: &TaskPane) -> El {
    let p = tokens::palette();
    let Some(usage) = pane.panel.usage() else {
        return inner;
    };
    let list = col()
        .role("list")
        .label(PanelTab::Usage.label())
        .w_full()
        .children(
            usage_lines(usage)
                .into_iter()
                .enumerate()
                .map(|(at, (label, value))| {
                    row()
                        .key(keys::panel_usage(at))
                        .role("listitem")
                        .label(format!("{label}: {value}"))
                        .w_full()
                        .h(size::PANEL_ROW_HEIGHT)
                        .gap(size::GUTTER)
                        .items_center()
                        .child(
                            text(label)
                                .font(tokens::body())
                                .color(tokens::color(p.text_secondary))
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate()
                                .a11y_hidden(),
                        )
                        .child(
                            text(value)
                                .font(tokens::body())
                                .color(tokens::color(p.text_primary))
                                .nowrap()
                                .a11y_hidden(),
                        )
                }),
        );
    inner.child(list)
}
