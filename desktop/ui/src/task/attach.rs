//! What the composer says besides the words: how careful the task is (board
//! S3, "Care: ask me first"), the button that would add an image, and the tray
//! of the images chosen for the message.
//!
//! Neither control does anything yet, and both say so where they are. The
//! care is a statement here, not a menu: the serve can make a task stricter
//! (`POST /sessions/{id}/care`, #1378, never looser) and the model lists what
//! could be offered (`TaskCare::choices`), but the control is not drawn yet.
//! The window's calls
//! to the serve carry words only, so the image button is disabled with the
//! reason (`attach_state`), and a message is not sent while the tray holds an
//! image (`Tray::holds_back`); the line [`held_back`] says so. Names come from
//! the model's tray already cleaned and cut; a key holds only the task and the
//! tray's counter.

use rune::{el, icon, row, text, El};
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::{attach_state, Chip, SendMode, TaskCare, TaskStop, TaskView};
use tole_desktop_model::tokens::size;

use super::keys;
use super::page::{TaskPane, IMAGE_ROUTE};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::{icons, tokens};

/// The care of the task, as a quiet statement with its reason (read after the
/// label, and shown as the tooltip).
pub fn care(view: &TaskView) -> El {
    let p = tokens::palette();
    let care = TaskCare::of(view.status.look_only);
    let label = words::care_label(care);
    let reason = words::care_reason(care);
    el().key(keys::CARE)
        .role("status")
        .label(label)
        .description(reason)
        .help(reason)
        .h(size::ROW_HEIGHT - size::GUTTER)
        .px(size::GUTTER)
        .items_center()
        .radius(size::ROW_HEIGHT)
        .border(size::HAIRLINE, tokens::color(p.line))
        .child(
            text(label)
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .nowrap()
                .a11y_hidden(),
        )
}

/// The button that would add an image: always disabled, with why.
pub fn attach_button(mode: SendMode) -> El {
    let p = tokens::palette();
    let why = words::attach_unavailable(attach_state(mode, IMAGE_ROUTE));
    el().key(keys::ATTACH)
        .role("button")
        .label(words::ATTACH_LABEL)
        .description(why)
        .help(why)
        .disabled(true)
        .size(size::ROW_HEIGHT, size::ROW_HEIGHT - size::GUTTER)
        .radius(size::RADIUS)
        .center()
        .child(
            icon(icons::plus(), size::ICON)
                .color(tokens::color(p.text_faint))
                .a11y_hidden(),
        )
}

/// One image of the tray: its name and size, and the button that takes it out.
fn chip<S: Host>(m: &Build, id: &str, c: &Chip) -> El {
    let p = tokens::palette();
    let (task, image) = (id.to_owned(), c.id);
    let label = words::image_chip(&c.name, c.bytes);
    el().key(keys::image(id, c.id))
        .role("group")
        .label(label.clone())
        .h(size::ROW_HEIGHT - size::GUTTER)
        .pl(size::GUTTER)
        .items_center()
        .gap(size::ROW_GAP)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .fill(tokens::color(p.raised))
        .child(
            text(label)
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .child(
            el().key(keys::remove_image(id, c.id))
                .role("button")
                .label(words::remove_image(&c.name))
                .focusable(true)
                .tab_index(m.tab_index(&Stop::Task(TaskStop::RemoveImage(c.id))))
                .size(
                    size::ROW_HEIGHT - size::GUTTER,
                    size::ROW_HEIGHT - size::GUTTER,
                )
                .center()
                .radius(size::RADIUS)
                .hover_fill(tokens::color(p.line))
                .on_press(move |s: &mut S| s.shell_mut().task.remove_image(&task, image))
                .child(
                    text(words::CLOSE_MARK)
                        .font(tokens::small())
                        .color(tokens::color(p.text_muted))
                        .a11y_hidden(),
                ),
        )
}

/// The tray above the box; nothing while it is empty.
pub fn tray<S: Host>(m: &Build, id: &str, pane: &TaskPane) -> Option<El> {
    if pane.tray.is_empty() {
        return None;
    }
    Some(
        row()
            .key(keys::TRAY)
            .role("group")
            .label(words::TRAY_LABEL)
            .w_full()
            .gap(size::ROW_GAP)
            .flex_wrap()
            .children(pane.tray.chips().iter().map(|c| chip::<S>(m, id, c))),
    )
}

/// The line that says the message waits because the tray holds an image this
/// window cannot send.
pub fn held_back(pane: &TaskPane) -> Option<El> {
    if !pane.tray.holds_back(IMAGE_ROUTE) {
        return None;
    }
    let p = tokens::palette();
    Some(
        text(words::IMAGES_HELD_BACK)
            .key(keys::IMAGES_HELD)
            .role("status")
            .font(tokens::small())
            .color(tokens::color(p.amber))
            .wrap()
            .min_w(0.0),
    )
}
