//! The OS keychain as a [`CredentialStore`].
//!
//! macOS: the login keychain, through the safe `security-framework` crate (a
//! generic password under the service name `tole-desktop`), so the desktop
//! adds no `unsafe` of its own. Another program that asks for the entry is
//! put in front of the owner by the system, and the entry belongs to the
//! owner, who can see and remove it in Keychain Access.
//!
//! Everywhere else there is no store yet (a Linux Secret Service and the
//! Windows Credential Manager are follow-ups): [`NoKeychain`] refuses every
//! write, so a key is never kept anywhere else, and says why.

use tole_desktop_model::{CredentialRef, CredentialStore, Secret, StoreError};

/// The text of the [`StoreError`] of a computer with no keychain; the error
/// is told apart by it, never by anything a system said.
pub const NO_KEYCHAIN_CODE: &str = "no keychain on this computer";

/// A store for a computer with no keychain the desktop can use: it keeps
/// nothing and knows nothing.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoKeychain;

impl CredentialStore for NoKeychain {
    fn put(&mut self, _: &CredentialRef, _: &Secret) -> Result<(), StoreError> {
        Err(StoreError(NO_KEYCHAIN_CODE.into()))
    }
    /// Not "nothing found": without a keychain the desktop cannot know whether
    /// the owner has a key, and says so (the setup stays unknown).
    fn get(&self, _: &CredentialRef) -> Result<Option<Secret>, StoreError> {
        Err(StoreError(NO_KEYCHAIN_CODE.into()))
    }
    /// Not "done": the desktop cannot know that nothing is there, so it does
    /// not claim that the key is gone.
    fn delete(&mut self, _: &CredentialRef) -> Result<(), StoreError> {
        Err(StoreError(NO_KEYCHAIN_CODE.into()))
    }
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::MacKeychain as OsKeychain;
#[cfg(not(target_os = "macos"))]
pub use NoKeychain as OsKeychain;
