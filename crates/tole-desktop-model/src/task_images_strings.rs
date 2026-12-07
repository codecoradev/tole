//! Words of the task composer's extras (board S3): why an image was not added,
//! the care statement, the image button and the tray. Part of
//! `strings::task` (re-exported by `task_strings`, split off to keep that file
//! under the size cap).

use crate::task::{AttachError, AttachState, TaskCare, MAX_IMAGES, MAX_IMAGE_BYTES};

/// Why an image was not added.
pub fn attach_error_text(error: AttachError) -> String {
    match error {
        AttachError::Empty => "That image is empty.".to_string(),
        AttachError::TooLarge { .. } => {
            let mb = MAX_IMAGE_BYTES / (1024 * 1024);
            format!("That image is larger than {mb} MB.")
        }
        AttachError::TooMany => format!("You can add up to {MAX_IMAGES} images to one message."),
        AttachError::NotAnImage => "Tole can read PNG, JPEG, GIF and WebP images.".to_string(),
    }
}

/// The care of the task, as the composer says it (board S3: "Care: ask me
/// first"). It is a statement, never a menu: no mark of a list on it. `None` is
/// a task whose care the serve did not state (an older serve, or a word this
/// window does not know): the window says it does not know, it never guesses.
pub fn care_label(care: Option<TaskCare>) -> &'static str {
    match care {
        Some(TaskCare::Configured) => "Care: as configured",
        Some(TaskCare::AskFirst) => "Care: ask me first",
        Some(TaskCare::LookOnly) => "Care: look only",
        None => "Care: not known",
    }
}

/// What the care means, said next to it. Each sentence is what the window and
/// the serve know and no more: reads never ask; what a task's own steps do is
/// said, and so is what a helper it starts is given. A task can be made
/// stricter, never looser from here; allowing more is done in the config.
pub fn care_reason(care: Option<TaskCare>) -> &'static str {
    match care {
        Some(TaskCare::Configured) => {
            "Tole follows your config: steps you allowed there run without asking, and any other step that changes something asks you first. You can make this task stricter; allowing more is done in your config."
        }
        Some(TaskCare::AskFirst) => {
            "Tole asks you before any step of this task that changes something, even one your config allows. Helpers it starts get none of your pre-allowed steps either, only the step that reports back to this task. Reading never asks. This cannot be loosened here."
        }
        Some(TaskCare::LookOnly) => {
            "This task was started in Look only mode: it can read, and nothing can be changed. It is fixed for the whole task."
        }
        None => {
            "This server did not say how careful Tole is in this task, so this window cannot say either."
        }
    }
}

/// The paperclip of the composer.
pub const ATTACH_LABEL: &str = "Add an image";

/// Why the paperclip does nothing, said where it is.
pub fn attach_unavailable(state: AttachState) -> &'static str {
    match state {
        AttachState::NoRoute => {
            "Images cannot be sent from this window yet: its connection to Tole carries words only."
        }
        AttachState::NotNow => "Images go with a new message, not with a note to a running task.",
        AttachState::Ready => ATTACH_LABEL,
    }
}

/// The images chosen for the message being written.
pub const TRAY_LABEL: &str = "Images for this message";
/// Above the box while it holds an image that cannot be sent.
pub const IMAGES_HELD_BACK: &str =
    "This window cannot send images yet, so the message was not sent. Remove the images to send your words.";

/// How big an image is: "340 KB", "1.2 MB".
pub fn image_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    match bytes {
        b if b < KB => format!("{b} B"),
        b if b < MB => format!("{} KB", b.div_ceil(KB)),
        b => format!("{:.1} MB", b as f64 / MB as f64),
    }
}

/// A chip of the tray: the file name and its size.
pub fn image_chip(name: &str, bytes: u64) -> String {
    format!("{name} \u{b7} {}", image_size(bytes))
}

/// The button that takes an image out of the tray.
pub fn remove_image(name: &str) -> String {
    format!("Remove {name}")
}
