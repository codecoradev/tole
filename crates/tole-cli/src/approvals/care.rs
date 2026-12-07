//! The care of a served session: how much it may do before it asks (#1378).
//!
//! The levels are a total order by strictness, and a session can only move up it:
//!
//! - [`Care::Configured`]: what the owner's config and profile give the session
//!   (`--allow`, `allow`, `trust`). Every tool that is not read-only and is not
//!   covered by that allow list asks first, and a destructive tool is never
//!   registered behind this approver.
//! - [`Care::AskFirst`]: the allow list is not applied. Every tool that is not
//!   read-only asks, whatever the owner pre-allowed; a deny pattern still denies.
//! - [`Care::LookOnly`]: plan mode. No tool that changes anything is registered.
//!   It is chosen when the session opens and cannot be reached afterwards (the
//!   registry is fixed), so it is only ever a starting level.
//!
//! The level is a [`CareHandle`] shared by the approver and the session. It
//! starts at the baseline and moves only by [`CareHandle::narrow`], an atomic
//! maximum, so no sequence of calls (and no race between two) lowers it. Nothing
//! here widens an allow list: the owner's file stays the only way to do that.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use tole_core::register::RegisterWrite;
use tole_core::storage::Storage;

/// A care level. The declaration order is the order of strictness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Care {
    Configured = 0,
    AskFirst = 1,
    LookOnly = 2,
}

impl Care {
    /// Every level, least strict first.
    pub const ALL: [Care; 3] = [Care::Configured, Care::AskFirst, Care::LookOnly];

    /// The wire word.
    pub fn as_str(self) -> &'static str {
        match self {
            Care::Configured => "configured",
            Care::AskFirst => "ask_first",
            Care::LookOnly => "look_only",
        }
    }

    /// The level a wire word names. Exact: no case folding, no trimming.
    pub fn parse(word: &str) -> Option<Care> {
        Care::ALL.into_iter().find(|c| c.as_str() == word)
    }
}

/// The session's current level, shared between its approver and its routes.
#[derive(Debug, Clone)]
pub struct CareHandle(Arc<AtomicU8>);

impl Default for CareHandle {
    fn default() -> Self {
        CareHandle::new(Care::Configured)
    }
}

impl CareHandle {
    /// A handle at `start`: the baseline of the session.
    pub fn new(start: Care) -> Self {
        CareHandle(Arc::new(AtomicU8::new(start as u8)))
    }

    /// The effective level.
    pub fn get(&self) -> Care {
        Care::ALL[usize::from(self.0.load(Ordering::SeqCst)).min(Care::ALL.len() - 1)]
    }

    /// Whether the owner's allow list is in force.
    pub fn allow_list_applies(&self) -> bool {
        self.get() == Care::Configured
    }

    /// Moves to `to` when that is stricter: `Ok(true)`; at the same level
    /// `Ok(false)`; a looser `to` is `Err(current)` and nothing changes.
    pub fn narrow(&self, to: Care) -> Result<bool, Care> {
        let before = self.0.fetch_max(to as u8, Ordering::SeqCst);
        match before.cmp(&(to as u8)) {
            std::cmp::Ordering::Less => Ok(true),
            std::cmp::Ordering::Equal => Ok(false),
            std::cmp::Ordering::Greater => Err(Care::ALL[usize::from(before).min(2)]),
        }
    }
}

/// `fact/care`: the register that records a tightening in the session log.
pub const REGISTER: (&str, &str) = ("fact", "care");

/// The register write that records `care`, a level the session has just reached.
pub fn record_write(care: Care) -> RegisterWrite {
    let at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let value = serde_json::json!({"care": care.as_str(), "atMs": at_ms});
    RegisterWrite::set(REGISTER.0, REGISTER.1, value)
}

/// The level a resumed session starts from, read from its log: a floor for the
/// baseline, never a way below it. An entry that names no level (a tampered
/// log) or `look_only` (which a route never writes and a session cannot reach
/// after it opened) is read as [`Care::AskFirst`]: the strictest level that can
/// be held, and the fail-closed one.
pub fn recorded_floor(storage: &dyn Storage) -> Care {
    let Some(v) = storage.get_register(REGISTER.0, REGISTER.1) else {
        return Care::Configured;
    };
    match v.get("care").and_then(|c| c.as_str()).and_then(Care::parse) {
        Some(Care::Configured) => Care::Configured,
        _ => Care::AskFirst,
    }
}
