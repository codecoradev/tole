//! The AI service of the owner (board S1, "Connect your AI"; issue #1037):
//! which service Tole thinks with, where its key is kept and whether the
//! window knows the key works.
//!
//! Tole reads its provider only from the environment of the serve
//! (`TOLE_BASE_URL`, `TOLE_MODEL`, `TOLE_API_KEY`). Owner decision of
//! 2026-12-07: the desktop keeps the key in the OS keychain and starts the
//! serve it supervises with these three in the environment of that child and
//! nowhere else. The model here is pure and holds no key text beyond a
//! [`Secret`]:
//!
//! - [`AiService`]: OpenAI, OpenRouter or another service by its address, with
//!   the address and the model it implies. The service and its address are not
//!   secret, but they are kept in the SAME keychain entry as the key
//!   ([`bind_key`]): a key must never be read back beside another service's
//!   address, and one entry is one write. (The repository has no file for
//!   desktop preferences, and none is made for this.)
//! - [`clean_key`]: the pasted key, trimmed and checked, as a [`Secret`].
//! - [`AiSetup`] and [`AiEvent`]: what the window may say about the key, as a
//!   reducer. `Works` and `Refused` come only from a [`ProviderFact`] (an HTTP
//!   status or a failed connection that the serve reports as a structured
//!   value), never from any text. A host passes on only the state it got from
//!   [`AiSetup::apply`] (`AiSetup` is a plain enum, so the language cannot stop
//!   a host from writing `Works`; a test in `tole-desktop` fails when host code
//!   outside the tests names it).

mod binding;
mod key;
mod service;
mod setup;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_hostile;

pub use binding::{bind_key, unbind_key};
pub use key::{clean_key, KeyError, MAX_KEY_CHARS, MIN_KEY_CHARS};
pub use service::{
    AddressError, AiService, ModelError, ServiceError, MAX_ADDRESS_CHARS, MAX_MODEL_CHARS,
    OPENAI_BASE_URL, OPENAI_MODEL, OPENROUTER_BASE_URL, OPENROUTER_MODEL,
};
pub use setup::{setup_from_fact, AiEvent, AiSetup, ProviderFact};

use crate::CredentialRef;

/// Where the saved key and its service are kept in a credential store: one
/// entry, made by [`bind_key`].
pub fn key_ref() -> CredentialRef {
    CredentialRef::for_ai("key")
}
