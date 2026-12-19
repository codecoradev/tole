//! The pasted key: what may be saved, checked before anything is.

use crate::Secret;

/// Shortest text taken for a key. Also what makes it safe to cut a key's own
/// text out of another text (the desktop does that to what the serve says).
pub const MIN_KEY_CHARS: usize = 8;
/// Longest text taken for a key.
pub const MAX_KEY_CHARS: usize = 512;

/// Why a pasted key was not taken. Never holds any of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    Empty,
    TooShort,
    TooLong,
    /// A space inside, a line break, a control character or one that is not
    /// plain ASCII: something other than a key was pasted.
    Characters,
}

/// The key from the text the owner pasted: the spaces and line breaks around
/// it are dropped (a paste often brings them), then it must be
/// [`MIN_KEY_CHARS`] to [`MAX_KEY_CHARS`] of plain printable ASCII with no
/// space inside. The text of a key is never part of the error.
pub fn clean_key(text: &str) -> Result<Secret, KeyError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(KeyError::Empty);
    }
    // Bytes, not characters: a key is ASCII, and a longer text is refused
    // before anything walks it.
    if text.len() > MAX_KEY_CHARS {
        return Err(KeyError::TooLong);
    }
    if !text.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(KeyError::Characters);
    }
    if text.len() < MIN_KEY_CHARS {
        return Err(KeyError::TooShort);
    }
    Ok(Secret::new(text))
}
