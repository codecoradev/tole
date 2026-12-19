//! The saved key and the service it is for, as ONE keychain entry.
//!
//! A key is only ever sent to the address of the service it was saved for.
//! Kept as two entries, a failed write or a crash between them could leave the
//! new key beside the old service, and the next start would send the key
//! somewhere it was never meant to go. One entry is one write: a store keeps
//! the old pair or the new pair, never a mix of the two.
//!
//! The text is `<choice>` and the key on the next line
//! ([`AiService::to_choice`] has no line break in it, and a key has none).
//! Whatever is read back goes through the same checks as typed text: the
//! entry can be changed by anything that can write the keychain.

use super::{clean_key, AiService};
use crate::Secret;

/// Longest entry read back: a choice, a line break and a key.
const MAX_ENTRY_BYTES: usize = 1024;

/// The entry to keep for `service` and `key`.
pub fn bind_key(service: &AiService, key: &Secret) -> Secret {
    Secret::new(format!("{}\n{}", service.to_choice(), key.expose()))
}

/// The service and the key of an entry read back, or `None` when it is not
/// one this desktop wrote and can use: no line break, a choice that does not
/// pass its checks, or a key that does not pass [`clean_key`] (too short or
/// long, a control character, a NUL). A key with a line break after it (a
/// paste into the keychain app) is taken without it.
pub fn unbind_key(entry: &Secret) -> Option<(AiService, Secret)> {
    let text = entry.expose();
    if text.len() > MAX_ENTRY_BYTES {
        return None;
    }
    let (choice, key) = text.split_once('\n')?;
    let service = AiService::from_choice(choice)?;
    Some((service, clean_key(key).ok()?))
}
