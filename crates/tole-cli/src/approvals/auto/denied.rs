//! What a person refused stays refused (#995): after a deny the judge is never
//! asked about that call again in that session, nor about any other call on the
//! same file, because an edit can be reworded without end. The marks are kept in
//! the process and written with the decision's own record. A deny that could not be
//! written leaves no trace in the log, so a session that is opened again has auto mode
//! only when its log carries the proof ([`sealed`]) that none is missing.

use super::{AutoEligibility, AutoMode, DecidedBy, OFF_REGISTER};
use crate::approvals::{now_ms, ApprovalQueue, ApprovalStatus, DecisionOutcome, PendingApproval};
use serde_json::json;
use std::path::Path;
use tole_core::register::RegisterWrite;
use tole_core::state::Pc;
use tole_core::storage::{Commit, Storage, StorageError};

/// `fact/approval_denied_<key>`.
const REGISTER: &str = "approval_denied_";

/// The names a call is refused under: its exact digest and its resolved target
/// (without case: some file systems have one file for both spellings).
pub(super) fn keys(digest: Option<&str>, target: Option<&str>) -> Vec<String> {
    let target = target.map(|t| {
        let name = format!("target\0{}", t.to_lowercase());
        tole_core::discussion::sha256_hex(name.as_bytes())
    });
    digest
        .map(str::to_string)
        .into_iter()
        .chain(target)
        .collect()
}

/// Cron, missions, sessions that did not opt in: no judge, a deny marks no new refusal.
pub const UNATTENDED: AutoEligibility = AutoEligibility::Never("unattended_scope");

fn keys_of(e: &PendingApproval) -> Vec<String> {
    match &e.auto {
        Some(a) if a.eligibility.never() != UNATTENDED.never() => {
            keys(e.call_digest.as_deref(), a.target.as_deref())
        }
        _ => Vec::new(),
    }
}

/// The marks to record with a person's deny; empty for any other end of `e` (a deny
/// that came too late: [`ApprovalQueue::late_denial`]).
pub(in crate::approvals) fn marks(e: &PendingApproval) -> Vec<String> {
    let by = e.auto.as_ref().and_then(|a| a.decided_by);
    let refused = e.status == ApprovalStatus::Denied && by == Some(DecidedBy::Human);
    if refused {
        keys_of(e)
    } else {
        Vec::new()
    }
}

pub fn writes(marks: &[String], approval_id: &str) -> impl Iterator<Item = RegisterWrite> {
    let value = json!({ "approvalId": approval_id });
    let write = |k: &String| RegisterWrite::set("fact", format!("{REGISTER}{k}"), value.clone());
    marks.iter().map(write).collect::<Vec<_>>().into_iter()
}

impl AutoMode {
    /// Refused from now on, and owed to the session's log until [`Self::recorded`].
    fn refuse(&self, session: &str, keys: &[String]) {
        let mut s = self.spent.lock().unwrap_or_else(|p| p.into_inner());
        let pairs = || keys.iter().map(|k| (session.to_string(), k.clone()));
        s.denied.extend(pairs());
        s.owed.extend(pairs());
    }

    /// The marks `keys` of a deny are in the session's log.
    pub fn recorded(&self, session: &str, keys: &[String]) {
        let mut s = self.spent.lock().unwrap_or_else(|p| p.into_inner());
        s.owed
            .retain(|(owner, k)| owner != session || !keys.contains(k));
    }

    /// A session goes live with (`on`) or without auto mode. Only one that had it from
    /// its first entry, or from a [`sealed`] log, may be sealed again: `off` is for good.
    /// So is a second `log` under the same id (a copied workspace): marks, debts and the
    /// writes that wait go by the id, and would vouch for the wrong file.
    pub fn track(&self, session: &str, log: &Path, on: bool) {
        let mut s = self.spent.lock().unwrap_or_else(|p| p.into_inner());
        let known = s.tracked.entry(session.to_string());
        let (one, may) = known.or_insert_with(|| (Some(log.to_path_buf()), on));
        *one = one.take().filter(|p| p == log);
        *may = on && one.is_some();
    }

    /// Seals the log of `session`: the proof for a later open that no deny is missing.
    /// Only for the end of the process, when no decision can be given any more: a deny of
    /// an entry that is still listed may come at any time, and one that cannot be written
    /// could not take the seal back. `Ok(false)`, and nothing written, when a deny is
    /// owed, when the session was not tracked, or when its turn is not over: a program
    /// that continues a turn can ask a person before it writes anything.
    pub fn seal(&self, session: &str, log: &mut dyn Storage) -> Result<bool, StorageError> {
        let clean = {
            let s = self.spent.lock().unwrap_or_else(|p| p.into_inner());
            s.tracked.get(session).is_some_and(|t| t.1)
                && !s.owed.iter().any(|(owner, _)| owner == session)
        };
        if !clean || !matches!(log.state().pc, Pc::Idle | Pc::Final) {
            return Ok(false);
        }
        let value = json!({"session": session, "seq": log.last_seq(), "atMs": now_ms()});
        log.commit(Commit::new().register(RegisterWrite::set(SEAL.0, SEAL.1, value)))?;
        Ok(true)
    }

    pub fn is_refused(&self, session: &str, keys: &[String]) -> bool {
        let s = self.spent.lock().unwrap_or_else(|p| p.into_inner());
        let mut pairs = keys.iter().map(|k| (session.to_string(), k.clone()));
        pairs.any(|p| s.denied.contains(&p))
    }

    /// Take over what the log of a session being opened says a person refused.
    pub fn recall(&self, session: &str, log: &dyn Storage) {
        let facts = log.list_register("fact").into_iter();
        let keys = facts.filter_map(|(k, _)| k.strip_prefix(REGISTER).map(str::to_string));
        let pairs = keys.map(|k| (session.to_string(), k)).collect::<Vec<_>>();
        let mut s = self.spent.lock().unwrap_or_else(|p| p.into_inner());
        s.denied.extend(pairs);
    }
}

impl ApprovalQueue {
    /// A person refused the call and the file that `refused` names: under the
    /// caller's entries lock, so no entry of either is claimed in between. Pending
    /// ones become a person's only, and a grant of the judge that nothing spent is
    /// withdrawn.
    pub(in crate::approvals) fn note_refusal(
        &self,
        list: &mut [PendingApproval],
        session: &str,
        refused: &[String],
    ) {
        let Some(mode) = self.auto.get() else { return };
        mode.refuse(session, refused);
        let named = |keys: Vec<String>| keys.iter().any(|k| refused.contains(k));
        for other in list.iter_mut().filter(|o| {
            let same = o.session_id == session && o.status == ApprovalStatus::Pending;
            same && named(keys_of(o))
        }) {
            if let Some(a) = other.auto.as_mut() {
                a.eligibility = AutoEligibility::Never("denied_by_person");
            }
        }
        let mut grants = self.one_shot.lock().unwrap_or_else(|p| p.into_inner());
        grants.retain(|(owner, _), g| {
            let target = g.auto_target.as_deref();
            target.is_none() || owner != session || !named(keys(g.digest.as_deref(), target))
        });
    }

    /// A person's deny of `e`, which the judge, the expiry or a person's own allow had
    /// settled first. That decision stands, a person's grant included, but the refusal
    /// counts from now on: its marks are in the outcome, to be recorded.
    pub(in crate::approvals) fn late_denial(
        &self,
        list: &mut [PendingApproval],
        e: &PendingApproval,
    ) -> DecisionOutcome {
        let mut outcome = e.outcome(false);
        let by = e.auto.as_ref().and_then(|a| a.decided_by);
        if let DecisionOutcome::Decided { deny_marks, .. } = &mut outcome {
            let refused = by == Some(DecidedBy::Human) && e.status == ApprovalStatus::Denied;
            if by.is_some() && !refused {
                *deny_marks = keys_of(e);
                self.note_refusal(list, &e.session_id, deny_marks);
            }
        }
        outcome
    }

    /// Did a person refuse this call or its file? Asked again before a grant the
    /// judge gave is spent.
    pub(in crate::approvals) fn person_refused(
        &self,
        session: &str,
        digest: &str,
        target: &str,
    ) -> bool {
        let mode = self.auto.get();
        mode.is_none_or(|m| m.is_refused(session, &keys(Some(digest), Some(target))))
    }
}

/// `fact/approval_auto_sealed`: the proof that the log holds every deny a person gave.
const SEAL: (&str, &str) = ("fact", "approval_auto_sealed");

/// Does the log of `session` prove that no deny of a person is missing from it? Only a
/// seal ([`AutoMode::seal`]) for that very session that is the last record of the log
/// does: whatever wrote after it, a turn of any program or a decision, voids it.
pub fn sealed(session: &str, log: &dyn Storage) -> bool {
    log.get_register(SEAL.0, SEAL.1).is_some_and(|v| {
        v["session"] == session && v["seq"].as_u64().map(|n| n + 1) == Some(log.last_seq())
    })
}

pub fn off_write() -> RegisterWrite {
    let value = json!({"enabled": false, "atMs": now_ms()});
    RegisterWrite::set(OFF_REGISTER.0, OFF_REGISTER.1, value)
}
