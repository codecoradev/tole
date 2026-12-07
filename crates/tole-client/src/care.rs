//! `POST /sessions/{id}/care` (#1378): make an open session stricter, never looser.
//!
//! The serve moves a session up the order `configured` < `ask_first` <
//! `look_only` and nowhere else. A level above the current one is recorded in
//! the session's log and takes effect at the next tool call; the same level is
//! a no-op; a lower one is a `409` that changes nothing. `look_only` is chosen
//! when the session opens (plan mode) and is a `409` for any other session.
//! Nothing in the request can add an allow pattern: the owner's config is the
//! only way to allow more.

use crate::client::Client;
use crate::error::Result;
use crate::route::Route;
use serde::{Deserialize, Serialize};

/// The level of a session as the config and profile left it.
pub const CARE_CONFIGURED: &str = "configured";
/// Every call that is not read-only asks, whatever the owner pre-allowed.
pub const CARE_ASK_FIRST: &str = "ask_first";
/// Plan mode: no tool that changes anything. Only a session that opened that way has it.
pub const CARE_LOOK_ONLY: &str = "look_only";

/// The body of `POST /sessions/{id}/care`: one field, one of the words above.
/// Any other key, a body over 256 bytes or an unknown word is refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct CareRequest {
    pub care: String,
}

impl CareRequest {
    pub fn new(care: impl Into<String>) -> Self {
        Self { care: care.into() }
    }
}

/// The answer: the level the session is at now, and whether this request moved it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct CareReply {
    pub id: String,
    pub care: String,
    pub changed: bool,
}

impl Client {
    /// Tighten the session's care. `409` for a looser level (the body names the
    /// level it is at), for `look_only` on a session that did not open in plan
    /// mode, and while a turn runs; `400` for an unknown word or extra fields;
    /// `403` for a read-only token.
    pub fn set_care(&self, id: &str, req: &CareRequest) -> Result<CareReply> {
        self.call(Route::Care, Some(id), "", Some(req))
    }
}
