//! The owner's AI service, as the environment of the serve the desktop starts.
//!
//! `tole serve` reads its provider only from `TOLE_BASE_URL`, `TOLE_MODEL` and
//! `TOLE_API_KEY` (`tole_core::provider::openai`; a test in `tole-cli` keeps the
//! names equal). Owner decision of 2026-12-07: the desktop, which holds the key
//! for the owner, sets those three on the child it supervises and on nothing
//! else:
//!
//! - on the child's environment only (`Command::env`), never the desktop's own
//!   (`std::env::set_var` is not used), so no other child of the desktop and no
//!   later code of this process inherits it;
//! - never in an argument, a file, a log line, an error or a state: `Debug`
//!   of [`ProviderEnv`] prints no key, and what the serve says on its standard
//!   error is cleaned of the key's text as each line arrives, before the
//!   desktop keeps any of it ([`ProviderEnv::scrub_line`]; no raw copy of a
//!   line is kept, and a key cut in two by a limit leaves no part of itself).
//!
//! The key is visible to the same user in `/proc/<pid>/environ` of the child
//! where the system allows it (`tole` marks itself non-dumpable, which closes
//! that for another user and for this user without privilege), and the serve
//! scrubs it from the environment of every command a model runs (ENV-1).

use std::fmt;
use std::process::Command;

// Re-exported so a host (and the real-binary test in `tole-cli`) builds a
// `ProviderEnv` without a dependency of its own on the model.
pub use tole_desktop_model::{AiService, Secret};

/// The environment variable of the provider's address.
pub const ENV_BASE_URL: &str = "TOLE_BASE_URL";
/// The environment variable of the model.
pub const ENV_MODEL: &str = "TOLE_MODEL";
/// The environment variable of the key. The name, not a secret.
pub const ENV_API_KEY: &str = "TOLE_API_KEY";

/// What the desktop hands to the serve it starts.
pub struct ProviderEnv {
    key: Secret,
    base_url: String,
    model: String,
}

impl ProviderEnv {
    pub fn new(service: &AiService, key: Secret) -> ProviderEnv {
        ProviderEnv {
            key,
            base_url: service.base_url(),
            model: service.model().to_owned(),
        }
    }

    /// The model the serve is asked to use: what a read of the serve's
    /// `GET /models` `default` says when a serve just started with this
    /// environment took it (evidence for that serve only; it says nothing of
    /// the key).
    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Put the three variables on `cmd`, which is about to start the serve.
    pub(super) fn apply(&self, cmd: &mut Command) {
        cmd.env(ENV_BASE_URL, &self.base_url)
            .env(ENV_MODEL, &self.model)
            .env(ENV_API_KEY, self.key.expose());
    }

    /// `text` with every copy of the key taken out. What a serve prints can
    /// carry a key (a provider's own error text can echo it), so everything
    /// the desktop keeps of it goes through here first.
    pub fn scrub(&self, text: &str) -> String {
        match self.key.expose() {
            "" => text.to_owned(),
            key => text.replace(key, "«key»"),
        }
    }

    /// [`ProviderEnv::scrub`] for one line the desktop is about to shorten.
    /// `cut_after` is true when `text` ends where a limit cut the line: a key
    /// that straddles the cut is then only partly in `text` and would not be
    /// found as a whole, so the longest start of the key that `text` ends with
    /// is taken off too. The scrub runs on the longer text first; cutting it
    /// to the length the desktop keeps is the caller's last step and cannot
    /// split a key, because no whole key is left in it.
    pub fn scrub_line(&self, text: &str, cut_after: bool) -> String {
        let key = self.key.expose();
        if key.is_empty() {
            return text.to_owned();
        }
        let whole = text.replace(key, "«key»");
        if !cut_after {
            return whole;
        }
        let tail = (1..key.len())
            .rev()
            .filter(|&n| key.is_char_boundary(n))
            .find(|&n| whole.ends_with(&key[..n]))
            .unwrap_or(0);
        whole[..whole.len() - tail].to_owned()
    }
}

impl fmt::Debug for ProviderEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderEnv")
            .field("key", &self.key)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .finish()
    }
}
