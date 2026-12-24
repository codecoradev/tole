//! The automatic side of the approval queue (#995): which entries are due, the
//! two claims and the final transition, all under the queue's one entries lock,
//! so a person, the hard expiry and the judge can never both settle an entry.
//!
//! `Pending` -> `judging` (a mark, a person may still decide and wins) ->
//! `committing` (one audit write, a person is told to wait) -> decided.

use super::denied::keys;
use super::{AutoEligibility, AutoEntry, AutoMode, AutoReason, Candidate, DecidedBy, MAX_RETAINED};
use crate::approvals::{now_ms, ApprovalEvent, ApprovalQueue, ApprovalStatus, PendingApproval};
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

/// One entry handed to the judge's worker. It is handed out once.
#[derive(Debug, Clone)]
pub struct JudgeJob {
    pub id: String,
    pub session_id: String,
    pub tool: String,
    pub call_digest: String,
    pub storage_path: PathBuf,
    pub candidate: Candidate,
    /// Both caps had room. False: deny it without asking.
    pub within_budget: bool,
}

/// What became of a claimed verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finished {
    /// The entry was settled with it.
    Applied,
    /// Something else settled the entry, or the switch went off: no effect.
    Lost,
}

impl Finished {
    pub fn as_str(self) -> &'static str {
        match self {
            Finished::Applied => "applied",
            Finished::Lost => "lost",
        }
    }
}

fn entry<'a>(list: &'a mut [PendingApproval], id: &str) -> Option<&'a mut PendingApproval> {
    list.iter_mut()
        .find(|e| e.id == id && e.status == ApprovalStatus::Pending)
}

impl ApprovalQueue {
    /// Install auto mode, once, at start-up. Without it the queue is what it was.
    pub fn install_auto(&self, mode: Arc<AutoMode>) {
        let _ = self.auto.set(mode);
    }

    pub fn auto_mode(&self) -> Option<&Arc<AutoMode>> {
        self.auto.get()
    }

    fn locked(&self) -> MutexGuard<'_, Vec<PendingApproval>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What a new entry carries; `None` without auto mode.
    pub(in crate::approvals) fn auto_entry(
        &self,
        (mut eligibility, target): (AutoEligibility, Option<String>),
        created_at_ms: u64,
        (session_id, digest): (&str, Option<&str>),
    ) -> Option<Box<AutoEntry>> {
        let mode = self.auto.get()?;
        if digest.is_none_or(|d| mode.was_judged(session_id, d)) {
            eligibility = AutoEligibility::Never("already_judged");
        }
        if mode.is_refused(session_id, &keys(digest, target.as_deref())) {
            eligibility = AutoEligibility::Never("denied_by_person");
        }
        let after = mode.policy.after;
        Some(Box::new(AutoEntry::new(
            (eligibility, target),
            created_at_ms,
            after,
        )))
    }

    /// The entries whose wait is over, each marked so that no later call returns
    /// it again. One that can no longer be judged becomes a person's only.
    pub fn claim_due(&self) -> Vec<JudgeJob> {
        self.expire_due();
        let Some(mode) = self.auto.get() else {
            return Vec::new();
        };
        let policy = &mode.policy;
        // What the judge and the audit still need before the hard expiry.
        let needed = policy.judge_timeout + super::COMMIT_GRACE;
        let last = Duration::from_secs(crate::approvals::EXPIRY_SECS).saturating_sub(needed);
        let mut jobs = Vec::new();
        for e in self.locked().iter_mut() {
            let Some(a) = e.auto.as_mut() else { continue };
            let Some(c) = a.eligibility.candidate().cloned() else {
                continue;
            };
            if e.status != ApprovalStatus::Pending || a.committing() {
                continue;
            }
            if a.judging {
                // Its verdict will be dropped: no longer announced.
                if !c.session.is_on() {
                    a.eligibility = AutoEligibility::Never("switched_off");
                }
                continue;
            }
            let digest = e.call_digest.clone().unwrap_or_default();
            let off = if !c.session.is_on() {
                Some("switched_off")
            } else if digest.is_empty() || mode.was_judged(&e.session_id, &digest) {
                Some("already_judged")
            } else if a.queued.elapsed() > last {
                Some("too_late")
            } else {
                None
            };
            if let Some(why) = off {
                a.eligibility = AutoEligibility::Never(why);
                continue;
            }
            if a.queued.elapsed() < policy.after || now_ms() < a.due_at_ms {
                continue;
            }
            a.judging = true;
            mode.mark_judged(&e.session_id, &digest);
            jobs.push(JudgeJob {
                id: e.id.clone(),
                session_id: e.session_id.clone(),
                tool: e.tool.clone(),
                call_digest: digest,
                storage_path: e.storage_path.clone(),
                candidate: c,
                within_budget: mode.charge(&e.session_id),
            });
        }
        jobs
    }

    /// Leave a claimed entry to a person: the judge will not be asked about it.
    pub fn human_only(&self, id: &str, why: &'static str) {
        if let Some(a) = entry(&mut self.locked(), id).and_then(|e| e.auto.as_mut()) {
            a.eligibility = AutoEligibility::Never(why);
            a.committing = None;
        }
    }

    /// Is the judge still to be asked about a claimed entry? Not after a person
    /// answered, the expiry, a person's deny of the same call or the switch.
    pub fn still_wanted(&self, id: &str) -> bool {
        self.expire_due();
        let mut list = self.locked();
        let a = entry(&mut list, id).and_then(|e| e.auto.as_ref());
        a.is_some_and(|a| a.judging && a.eligibility.candidate().is_some_and(|c| c.session.is_on()))
    }

    /// Take the entry for the time of one audit write, with the session's log
    /// already locked, so that nothing is waited for while it is held. False: a person or the
    /// expiry was first, or auto mode was switched off; the verdict is dropped.
    pub fn claim_commit(&self, id: &str) -> bool {
        self.expire_due();
        let mut list = self.locked();
        let Some(a) = entry(&mut list, id).and_then(|e| e.auto.as_mut()) else {
            return false;
        };
        let on = a.eligibility.candidate().is_some_and(|c| c.session.is_on());
        if !a.judging || a.committing.is_some() || !on {
            return false;
        }
        a.committing = Some(Instant::now());
        true
    }

    /// Settle a claimed entry, after its verdict was recorded. `Ok(())` allows it
    /// and grants the one-shot for the judged target; an `Err` denies it.
    pub fn finish_auto(&self, id: &str, verdict: Result<(), AutoReason>) -> Finished {
        let resolved = {
            let mut list = self.locked();
            let Some(e) = entry(&mut list, id) else {
                return Finished::Lost;
            };
            let claimed = e.auto.as_ref().is_some_and(|a| {
                a.committing() && a.eligibility.candidate().is_some_and(|c| c.session.is_on())
            });
            if !claimed {
                // Still pending, but no longer the judge's: a person need not wait
                // for the claim to run out, and no review is announced.
                if let Some(a) = &mut e.auto {
                    if a.committing.take().is_some() && a.eligibility.candidate().is_some() {
                        a.eligibility = AutoEligibility::Never("verdict_dropped");
                    }
                }
                return Finished::Lost;
            }
            let reason = verdict.err().unwrap_or(AutoReason::Allowed);
            self.leave_pending(e, verdict.is_ok(), DecidedBy::Auto, Some(reason));
            e.clone()
        };
        self.notify(|| ApprovalEvent::Resolved {
            info: (&resolved).into(),
            status: resolved.status,
        });
        Finished::Applied
    }

    /// Withdraw the grant of approval `id` if the judge gave it and nothing spent
    /// it. A person's grant for the same call stays.
    pub fn revoke_auto(&self, id: &str) {
        let key = {
            let list = self.locked();
            let e = list.iter().find(|e| e.id == id);
            e.map(|e| (e.session_id.clone(), e.fingerprint))
        };
        let Some(key) = key else { return };
        let mut grants = self.one_shot.lock().unwrap_or_else(|p| p.into_inner());
        if grants.get(&key).is_some_and(|g| g.auto_target.is_some()) {
            grants.remove(&key);
        }
    }

    /// The kill switch (A17): off for every session until a restart. Waiting
    /// entries become a person's, judges in flight are ignored and automatic
    /// grants that nothing spent are withdrawn. False without auto mode.
    pub fn switch_auto_off(&self) -> bool {
        let Some(mode) = self.auto.get() else {
            return false;
        };
        mode.switch_off();
        for e in self.locked().iter_mut() {
            if let (ApprovalStatus::Pending, Some(a)) = (e.status, e.auto.as_mut()) {
                a.committing = None;
                if a.eligibility.candidate().is_some() {
                    a.eligibility = AutoEligibility::Never("switched_off");
                }
            }
        }
        self.one_shot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|_, g| g.auto_target.is_none());
        true
    }
}

/// Keeps the newest [`MAX_RETAINED`] decided entries, whoever decided them, and every
/// one that waits. Without auto mode no entry is counted here.
pub(in crate::approvals) fn trim_retained(list: &mut Vec<PendingApproval>) {
    let decided = |e: &PendingApproval| e.auto.as_ref().and_then(|a| a.decided);
    let at = list.iter().enumerate();
    let mut at: Vec<_> = at.filter_map(|(n, e)| Some((decided(e)?, n))).collect();
    let over = at.len().saturating_sub(MAX_RETAINED);
    at.sort_unstable();
    let mut n = 0..;
    list.retain(|_| {
        let n = n.next();
        !at[..over].iter().any(|old| Some(old.1) == n)
    });
}
