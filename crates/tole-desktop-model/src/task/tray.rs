//! The images the owner added to a message, before it is sent (board S3: the
//! paperclip of the composer).
//!
//! The rules are those of [`Composer::attach`]: a name that looks like a png,
//! jpg, jpeg, gif or webp, at most [`MAX_IMAGE_BYTES`] and not empty, at most
//! [`MAX_IMAGES`] to a message. The tray holds only a cleaned name and a size;
//! it never reads a file (the host does, with a size cap), and never keeps a
//! path or content. The id of a chip is a counter, so the window keys its
//! elements by it and never by the name.
//!
//! Whether an image can be sent at all depends on the route the window has to
//! the serve ([`ImageRoute`]): the serve takes images (`POST /sessions/{id}/images`
//! then `images` on the prompt), but a task call of this window carries text
//! only (`TaskCall::Send(String)`). While that is so, [`attach_state`] says
//! [`AttachState::NoRoute`], the window does not offer to add an image, and
//! a message is not sent while the tray holds one (it would go without it):
//! see [`Tray::holds_back`].

use super::composer::{check_image, AttachError, Attachment, AttachmentId, MAX_IMAGES};
use super::event::MAX_TARGET_CHARS;
use super::status::SendMode;
use crate::plain::printable;

/// What a task call of the window can carry besides text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageRoute {
    /// The text only (`TaskCall::Send(String)`): the route of this window now.
    TextOnly,
    /// Images, uploaded to the session first and named in the prompt.
    Images,
}

/// Whether the paperclip does something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachState {
    /// An image can be added.
    Ready,
    /// The window cannot send an image: see [`ImageRoute`].
    NoRoute,
    /// Images go with a new message, not with a note to a running turn or
    /// while the task cannot take one.
    NotNow,
}

/// What the paperclip does for a task in `mode` over `route`.
pub fn attach_state(mode: SendMode, route: ImageRoute) -> AttachState {
    match (route, super::Composer::can_attach(mode)) {
        (ImageRoute::TextOnly, _) => AttachState::NoRoute,
        (ImageRoute::Images, false) => AttachState::NotNow,
        (ImageRoute::Images, true) => AttachState::Ready,
    }
}

/// One image of the tray, as a chip shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub id: AttachmentId,
    /// The file name, made printable and cut; never a path.
    pub name: String,
    pub bytes: u64,
}

/// The images added to the message being written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tray {
    items: Vec<Attachment>,
    next_id: u32,
}

impl Tray {
    /// Add an image by its file name and size (the host read both, with a cap).
    pub fn attach(&mut self, name: &str, bytes: u64) -> Result<AttachmentId, AttachError> {
        check_image(self.items.len(), name, bytes)?;
        let id = AttachmentId(self.next_id);
        self.next_id += 1;
        // Only the file's own name is kept: a directory in front of it (either
        // separator) is dropped before the name is cleaned.
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let name = printable(base, MAX_TARGET_CHARS);
        self.items.push(Attachment { id, name, bytes });
        Ok(id)
    }

    pub fn remove(&mut self, id: AttachmentId) {
        self.items.retain(|a| a.id != id);
    }

    pub fn items(&self) -> &[Attachment] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The chips, in the order the images were added.
    pub fn chips(&self) -> Vec<Chip> {
        (self.items.iter())
            .map(|a| Chip {
                id: a.id,
                name: a.name.clone(),
                bytes: a.bytes,
            })
            .collect()
    }

    /// Room for more: the limit is [`MAX_IMAGES`].
    pub fn is_full(&self) -> bool {
        self.items.len() >= MAX_IMAGES
    }

    /// The message must not go while the tray holds an image the route cannot
    /// carry: it would be sent without it and say nothing.
    pub fn holds_back(&self, route: ImageRoute) -> bool {
        route == ImageRoute::TextOnly && !self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{Phase, MAX_IMAGE_BYTES};

    #[test]
    fn the_tray_keeps_the_limits_of_the_composer_and_never_a_path() {
        let mut t = Tray::default();
        let a = t.attach("shot.PNG", 1_000).unwrap();
        assert_eq!(t.attach("notes.txt", 5), Err(AttachError::NotAnImage));
        assert_eq!(t.attach("e.png", 0), Err(AttachError::Empty));
        let over = MAX_IMAGE_BYTES + 1;
        assert_eq!(
            t.attach("big.png", over),
            Err(AttachError::TooLarge { bytes: over })
        );
        assert!(t.attach("exact.png", MAX_IMAGE_BYTES).is_ok());
        while !t.is_full() {
            t.attach("x.webp", 3).unwrap();
        }
        assert_eq!(t.attach("one-more.gif", 3), Err(AttachError::TooMany));
        assert_eq!(t.items().len(), MAX_IMAGES);
        t.remove(a);
        assert!(!t.is_full() && t.items().iter().all(|i| i.id != a));
        // A removed id is not reused: a chip's key never names another image.
        let b = t.attach("y.jpg", 3).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn a_hostile_name_is_cleaned_and_a_refused_image_leaves_the_tray_as_it_was() {
        let mut t = Tray::default();
        t.attach("evil\u{202e}gnp.exe\u{7}\n.png", 10).unwrap();
        let name = &t.chips()[0].name;
        assert!(!name.chars().any(crate::is_hidden_char), "{name:?}");
        let before = t.clone();
        assert!(t.attach("../../etc/passwd", 10).is_err());
        assert_eq!(t, before);
    }

    #[test]
    fn a_directory_in_front_of_the_name_is_never_kept() {
        let mut t = Tray::default();
        t.attach("/home/u/private/shot.png", 10).unwrap();
        t.attach("C:\\Users\\u\\Pictures\\scan.JPG", 10).unwrap();
        t.attach("..\\up/mixed\\both.webp", 10).unwrap();
        let names: Vec<_> = t.chips().into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["shot.png", "scan.JPG", "both.webp"]);
    }

    #[test]
    fn this_window_has_no_image_route_so_a_filled_tray_holds_the_message_back() {
        let mut t = Tray::default();
        assert!(!t.holds_back(ImageRoute::TextOnly));
        t.attach("a.png", 10).unwrap();
        assert!(t.holds_back(ImageRoute::TextOnly));
        assert!(!t.holds_back(ImageRoute::Images));
        for mode in [
            SendMode::Send,
            SendMode::Steer,
            SendMode::Disabled(Phase::Offline),
        ] {
            assert_eq!(
                attach_state(mode, ImageRoute::TextOnly),
                AttachState::NoRoute
            );
        }
        assert_eq!(
            attach_state(SendMode::Send, ImageRoute::Images),
            AttachState::Ready
        );
        assert_eq!(
            attach_state(SendMode::Steer, ImageRoute::Images),
            AttachState::NotNow
        );
    }
}
