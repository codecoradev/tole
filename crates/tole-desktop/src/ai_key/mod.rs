//! The owner's AI service key in the desktop (owner decision of 2026-12-07,
//! board S1 "Connect your AI", issue #1037).
//!
//! The desktop keeps the key in the OS keychain (a [`CredentialStore`]) and
//! starts the serve it supervises with the key in the environment of that
//! child (`supervisor::provider`). Where the key goes:
//!
//! | place | holds the key |
//! |---|---|
//! | the OS keychain | yes, as the owner's own entry, ONE entry with the service it is for ([`bind_key`]); never a file of the desktop |
//! | this process's memory | a [`Secret`] inside a [`ProviderEnv`], until the desktop ends |
//! | the child's environment | yes, until the serve ends |
//! | an argument, a file, a log, an error, a state, the window | never |
//! | a request to the serve | never: there is no route for it (docs/faces.md) |
//!
//! [`AiKey`] is the keychain side and the state the window shows
//! ([`AiSetup`]); `flow` joins it to the supervisor for the three things the
//! owner asks of it: save and check, check again, and remove.
//!
//! A computer with no keychain this desktop can use ([`keychain::NoKeychain`],
//! today everything but macOS) saves nothing: the key is never kept anywhere
//! else, so the owner is told and nothing is stored.

pub mod flow;
pub mod keychain;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_flow;
#[cfg(test)]
mod tests_hostile;

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use tole_desktop_model::{
    bind_key, key_ref, unbind_key, AiEvent, AiService, AiSetup, CredentialStore, Secret, StoreError,
};

use crate::supervisor::ProviderEnv;

/// Why the keychain side of an action failed. Holds no secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiKeyError {
    /// This computer has no keychain the desktop can use. Nothing was stored.
    NoKeychain,
    /// The keychain answered with a failure (locked, refused, broken); the
    /// text is the system's own and is for a developer, not the owner.
    Keychain(String),
}

impl AiKeyError {
    /// What the owner is told.
    pub fn words(&self) -> &'static str {
        use tole_desktop_model::strings::ai as words;
        match self {
            AiKeyError::NoKeychain => words::NO_KEYCHAIN,
            AiKeyError::Keychain(_) => words::KEYCHAIN_FAILED,
        }
    }
}

impl fmt::Display for AiKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.words())
    }
}

impl std::error::Error for AiKeyError {}

impl From<StoreError> for AiKeyError {
    fn from(e: StoreError) -> AiKeyError {
        if e.0 == keychain::NO_KEYCHAIN_CODE {
            AiKeyError::NoKeychain
        } else {
            AiKeyError::Keychain(e.0)
        }
    }
}

#[derive(Default)]
struct Held {
    /// `None` until the keychain was read.
    setup: Option<AiSetup>,
    service: Option<AiService>,
    provider: Option<Arc<ProviderEnv>>,
    /// The last restart of the serve with the saved key failed, so the serve
    /// that runs may not hold it (it can hold an older key).
    not_restarted: bool,
}

/// The keychain and what the window knows of the key.
pub struct AiKey {
    store: Mutex<Box<dyn CredentialStore + Send>>,
    held: Mutex<Held>,
    /// One at a time: a load, a save, a removal, or a connect, check or
    /// disconnect (`flow`) runs from its first read to its last write without
    /// another one in between, so a check can never start the serve again
    /// with a key a disconnect has just removed.
    op: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl AiKey {
    pub fn new(store: impl CredentialStore + Send + 'static) -> AiKey {
        AiKey {
            store: Mutex::new(Box::new(store)),
            held: Mutex::new(Held::default()),
            op: Mutex::new(()),
        }
    }

    /// Held for the whole of one operation (see `op`). The `*_locked` methods
    /// are for a caller that holds it.
    pub(crate) fn exclusive(&self) -> MutexGuard<'_, ()> {
        lock(&self.op)
    }

    /// Over the keychain of this computer (or the store that refuses to keep
    /// anything where there is none).
    pub fn os() -> AiKey {
        AiKey::new(keychain::OsKeychain)
    }

    /// What the window may say of the key: `None` until the keychain was read
    /// (a failed read leaves it so), which is exactly what a moment takes as
    /// "the host reports nothing".
    pub fn setup(&self) -> Option<AiSetup> {
        lock(&self.held).setup
    }

    /// What the owner is told when the key is saved but the serve could not be
    /// restarted with it: the serve that runs may hold an older key, or none.
    pub fn restart_words(&self) -> Option<&'static str> {
        lock(&self.held)
            .not_restarted
            .then_some(tole_desktop_model::strings::ai::KEY_NOT_YET_IN_USE)
    }

    pub(crate) fn set_not_restarted(&self, failed: bool) {
        lock(&self.held).not_restarted = failed;
    }

    /// The service the saved key is for.
    pub fn service(&self) -> Option<AiService> {
        lock(&self.held).service.clone()
    }

    /// The environment for the serve, when a key and its service are saved.
    pub fn provider(&self) -> Option<Arc<ProviderEnv>> {
        lock(&self.held).provider.clone()
    }

    /// Only the code of this module moves the state (private on purpose: a
    /// host outside `ai_key` cannot feed it an event, `Provider` ones above
    /// all; `flow::provider_fact` is the one place a fact is born, and a test
    /// in `tests_hostile` scans for the rest).
    fn apply(&self, event: AiEvent) -> AiSetup {
        let mut held = lock(&self.held);
        let next = held.setup.unwrap_or(AiSetup::NotSet).apply(event);
        held.setup = Some(next);
        next
    }

    /// Read the keychain. A usable key and service are the answer. An entry
    /// that is not a usable pair (no service, a service that does not pass its
    /// checks, a key that does not pass [`tole_desktop_model::clean_key`]) is
    /// not used and is left where it is (it is the owner's entry, not deleted
    /// here): the setup is then `NotSet`. A failed read leaves nothing known:
    /// the setup, the service and the provider all go back to unknown, so a
    /// window never keeps saying what an earlier read found.
    pub fn load(&self) -> Result<Option<Arc<ProviderEnv>>, AiKeyError> {
        let _op = self.exclusive();
        self.load_locked()
    }

    pub(crate) fn load_locked(&self) -> Result<Option<Arc<ProviderEnv>>, AiKeyError> {
        let read = lock(&self.store).get(&key_ref());
        let mut held = lock(&self.held);
        let entry = match read {
            Ok(entry) => entry,
            Err(e) => {
                *held = Held::default();
                return Err(e.into());
            }
        };
        let found = entry.as_ref().and_then(unbind_key);
        let event = if found.is_some() {
            AiEvent::Found
        } else {
            AiEvent::NothingFound
        };
        held.setup = Some(held.setup.unwrap_or(AiSetup::NotSet).apply(event));
        let provider = found.map(|(service, key)| {
            let env = Arc::new(ProviderEnv::new(&service, key));
            held.service = Some(service);
            env
        });
        if provider.is_none() {
            held.service = None;
        }
        held.provider = provider.clone();
        Ok(provider)
    }

    /// Keep the key and its service in the keychain, as one entry: one write,
    /// so the keychain holds the old pair or the new pair and never a key
    /// beside another service's address. On `Err` nothing was changed (the old
    /// pair, if any, is still there and still what is held). The state after
    /// is `Saved`; nothing is claimed about the service.
    pub fn save(&self, service: AiService, key: Secret) -> Result<Arc<ProviderEnv>, AiKeyError> {
        let _op = self.exclusive();
        self.save_locked(service, key)
    }

    pub(crate) fn save_locked(
        &self,
        service: AiService,
        key: Secret,
    ) -> Result<Arc<ProviderEnv>, AiKeyError> {
        let entry = bind_key(&service, &key);
        lock(&self.store).put(&key_ref(), &entry)?;
        let provider = Arc::new(ProviderEnv::new(&service, key));
        let mut held = lock(&self.held);
        held.setup = Some(AiSetup::Saved);
        held.service = Some(service);
        held.provider = Some(Arc::clone(&provider));
        Ok(provider)
    }

    /// Take the key and its service out of the keychain: one delete. When it
    /// fails nothing was changed and the error says so; what is held stays
    /// what the keychain still has.
    pub fn remove(&self) -> Result<(), AiKeyError> {
        let _op = self.exclusive();
        self.remove_locked()
    }

    pub(crate) fn remove_locked(&self) -> Result<(), AiKeyError> {
        lock(&self.store).delete(&key_ref())?;
        let mut held = lock(&self.held);
        held.setup = Some(AiSetup::NotSet);
        held.service = None;
        held.provider = None;
        Ok(())
    }
}
