//! The side panel of the task page (board S3): Files, Changes, History and
//! Usage, beside the transcript.
//!
//! Every rule is the model's (`TaskPanel`: the tab states, the search, the
//! sort, the bounds, `PanelFeed`); this draws it and binds a press to the
//! model's own reducer. Nothing in a row's key is a word from a file or a
//! model: rows are keyed by their place. The words of a file, a change or a
//! prompt were made printable and cut when the panel took them, and are never
//! put in a label's key.
//!
//! - [`head`]: the four tabs and the button that hides the panel.
//! - [`body`]: what a tab shows under its heading, by the state the model
//!   reads (not read, reading, failed, unavailable, empty, rows).
//! - [`files`]: the Files controls (search, sort) and rows;
//!   [`lists`]: the Changes and History rows; [`usage`]: the Usage lines.

mod body;
mod files;
mod head;
mod lists;
mod usage;

use rune::{col, El};
use tole_desktop_model::tokens::size;

use super::keys;
use super::page::TaskPane;
use crate::build::Build;
use crate::model::Host;
use crate::tokens;

/// The panel of the task `id`: open, with its head and the selected tab; or,
/// while the owner has hidden it, a narrow column with the button that shows it
/// again.
pub fn panel<S: Host>(m: &Build, id: &str, pane: &TaskPane) -> El {
    let p = tokens::palette();
    let edge = [size::HAIRLINE, 0.0, 0.0, 0.0];
    if !pane.panel.is_open() {
        return col()
            .key(keys::PANEL)
            .role("complementary")
            .label(tole_desktop_model::strings::panel::NAME)
            .h_full()
            .px(size::GUTTER)
            .py(size::GUTTER)
            .border_sides(edge, tokens::color(p.line))
            .child(head::toggle::<S>(m, id, false));
    }
    col()
        .key(keys::PANEL)
        .role("complementary")
        .label(tole_desktop_model::strings::panel::NAME)
        .w(size::PANEL_WIDTH)
        .h_full()
        .shrink()
        .border_sides(edge, tokens::color(p.line))
        .child(head::head::<S>(m, id, pane))
        .child(body::body::<S>(m, id, pane))
}
