//! The care of a served session: how much it may do before it asks.
//!
//! The levels are a total order by strictness, and a session can only move up it:
//!
//! - [`Care::Configured`]: what the owner's config and profile give the session
//!   (`--allow`, `allow`, `trust`). Every tool that is not read-only and is not
//!   covered by that allow list asks first. A destructive tool is not
//!   registered behind this approver at any level.
//! - [`Care::AskFirst`]: the allow list is not consulted, deny patterns
//!   included. Every tool that is not read-only asks the owner, whatever the
//!   owner pre-allowed. A helper agent the session starts (`delegate`,
//!   `agent_start`) or a cron job it creates is given none of the owner's allow
//!   entries either, only the deny ones, so what it does asks too. A delegated
//!   child is still pre-allowed to report back to the session
//!   (`delegate_report`, and `handoff_submit` when it has a role).
//! - [`Care::LookOnly`]: plan mode. No tool that changes anything is registered.
//!   It is chosen when the session opens and cannot be reached afterwards (the
//!   registry is fixed), so it is only ever a starting level.
//!
//! The level is a [`CareHandle`] shared by the approver and the session. It
//! starts at the baseline and moves only by [`CareHandle::narrow`], an atomic
//! maximum, so no sequence of calls (and no race between two) lowers it. Nothing
//! here widens an allow list: the owner's file stays the only way to do that.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, Weak};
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

/// Whether a helper the session started may still be unsettled (running or
/// queued). The delegation host implements it; the care route asks it, because
/// a helper that is already running keeps the allow list it was given and a
/// request cannot tighten it afterwards. Unknown reads as running: after a
/// resume the host cannot tell its own helpers from another session's, so any
/// unsettled helper in the workspace's delegation log counts.
pub trait ChildProbe: Send + Sync {
    fn unsettled(&self) -> bool;
}

/// The session's current level, shared between its approver, the helpers it
/// starts and its routes.
#[derive(Clone)]
pub struct CareHandle {
    level: Arc<AtomicU8>,
    probe: Arc<Mutex<Option<Weak<dyn ChildProbe>>>>,
}

impl std::fmt::Debug for CareHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("CareHandle").field(&self.get()).finish()
    }
}

impl Default for CareHandle {
    fn default() -> Self {
        CareHandle::new(Care::Configured)
    }
}

impl CareHandle {
    /// A handle at `start`: the baseline of the session.
    pub fn new(start: Care) -> Self {
        CareHandle {
            level: Arc::new(AtomicU8::new(start as u8)),
            probe: Arc::default(),
        }
    }

    /// Register the host that knows about the session's helpers (kept weakly:
    /// the host holds this handle too).
    pub fn set_probe(&self, probe: Weak<dyn ChildProbe>) {
        *self.probe.lock().unwrap_or_else(|p| p.into_inner()) = Some(probe);
    }

    /// Whether a helper this session started has not settled yet.
    pub fn children_unsettled(&self) -> bool {
        let guard = self.probe.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .as_ref()
            .and_then(Weak::upgrade)
            .is_some_and(|p| p.unsettled())
    }

    /// The allow list a helper or a cron job may be given at this level: the
    /// list as it is while the owner's allow list is in force, otherwise only
    /// its deny entries (`!pattern`), so none of the owner's allow entries reach it
    /// (the harness adds a delegated child's report tool afterwards).
    pub fn restrict(&self, allow: &[String]) -> Vec<String> {
        if self.allow_list_applies() {
            return allow.to_vec();
        }
        let deny = tole_core::approval::DENY_PREFIX;
        allow
            .iter()
            .filter(|p| p.starts_with(deny))
            .cloned()
            .collect()
    }

    /// The effective level.
    pub fn get(&self) -> Care {
        Care::ALL[usize::from(self.level.load(Ordering::SeqCst)).min(Care::ALL.len() - 1)]
    }

    /// Whether the owner's allow list is in force.
    pub fn allow_list_applies(&self) -> bool {
        self.get() == Care::Configured
    }

    /// Moves to `to` when that is stricter: `Ok(true)`; at the same level
    /// `Ok(false)`; a looser `to` is `Err(current)` and nothing changes.
    pub fn narrow(&self, to: Care) -> Result<bool, Care> {
        let before = self.level.fetch_max(to as u8, Ordering::SeqCst);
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
/// baseline, never a way below it. The register is last-write-wins, so no value
/// of it may lower anything: ANY entry present reads as at least
/// [`Care::AskFirst`], a recorded `configured`, a tampered value and `look_only`
/// alike (the route never writes the first, and a session cannot reach the last
/// after it opened). A hand-written entry can only make a session stricter.
pub fn recorded_floor(storage: &dyn Storage) -> Care {
    match storage.get_register(REGISTER.0, REGISTER.1) {
        None => Care::Configured,
        Some(_) => Care::AskFirst,
    }
}
