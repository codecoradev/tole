//! How an entry is settled, and the one-shot grants of an allow: given in that transition,
//! spent once by the replayed call (split out of `approvals.rs`, #1251 size ratchet).

use super::auto::{self, AutoReason, DecidedBy};
use super::{now_ms, ApprovalQueue, ApprovalStatus, DecisionOutcome, PendingApproval, EXPIRY_SECS};

/// A granted one-shot.
pub(super) struct OneShot {
    /// When (unix milliseconds), for the stale sweep.
    pub(super) granted: u64,
    /// The approved call's digest, which a take must match.
    pub(super) digest: Option<String>,
    /// Granted by the judge (#995): the target it was granted for, checked
    /// again when it is spent. `None` for a person's grant.
    pub(super) auto_target: Option<String>,
}

impl PendingApproval {
    /// Is the hard expiry past? Never while an audited allow is being applied.
    pub(super) fn overdue(&self, now: u64) -> bool {
        let late = now.saturating_sub(self.created_at_ms) > EXPIRY_SECS * 1000;
        match &self.auto {
            None => late,
            Some(a) => a.overdue(late, now, self.created_at_ms),
        }
    }

    /// The one place an entry leaves `Pending`; the caller holds the lock and
    /// has checked that it is.
    pub(super) fn settle(&mut self, to: ApprovalStatus, by: DecidedBy, reason: Option<AutoReason>) {
        self.status = to;
        if let Some(a) = &mut self.auto {
            a.settle(by, reason);
        }
    }

    pub(super) fn outcome(&self, transitioned: bool) -> DecisionOutcome {
        DecisionOutcome::Decided {
            status: self.status,
            session_id: self.session_id.clone(),
            tool: self.tool.clone(),
            transitioned,
            decided_by: self.auto.as_ref().and_then(|a| a.decided_by),
            deny_marks: auto::marks(self),
        }
    }
}

impl ApprovalQueue {
    /// Settle a pending entry as allowed (which grants the one-shot) or denied,
    /// for a person and the judge alike. The caller holds the entries lock.
    pub(super) fn leave_pending(
        &self,
        e: &mut PendingApproval,
        allow: bool,
        by: DecidedBy,
        reason: Option<AutoReason>,
    ) {
        if !allow {
            return e.settle(ApprovalStatus::Denied, by, reason);
        }
        let judged = e.auto.as_ref().and_then(|a| a.eligibility.candidate());
        let auto_target = match by {
            DecidedBy::Human => None,
            // An empty target matches no call.
            _ => Some(judged.map(|c| c.target.clone()).unwrap_or_default()),
        };
        e.settle(ApprovalStatus::Approved, by, reason);
        let mut grants = self.one_shot.lock().unwrap_or_else(|p| p.into_inner());
        let key = (e.session_id.clone(), e.fingerprint);
        // A person's unspent grant of this very call stays theirs: the judge's would
        // be withdrawn with the switch, or when its turn ends.
        let by_person =
            |g: &OneShot| g.auto_target.is_none() && g.digest.as_ref() == e.call_digest.as_ref();
        if auto_target.is_some() && grants.get(&key).is_some_and(by_person) {
            return;
        }
        let grant = OneShot {
            granted: now_ms(),
            digest: e.call_digest.clone(),
            auto_target,
        };
        grants.insert(key, grant);
    }

    /// Consume a one-shot approval for a replayed call (exactly once,
    /// and only for the SAME session that queued it), only when `digest`
    /// equals the approved call's own (#1548); a mismatch leaves it.
    /// An automatic grant is never taken here: see [`Self::spend`].
    #[cfg(test)]
    pub(crate) fn take_one_shot(&self, session_id: &str, fp: u64, digest: Option<&str>) -> bool {
        self.spend(session_id, fp, digest, |_| false)
    }

    /// [`Self::take_one_shot`], where a grant the judge gave (#995) also needs
    /// `still_ok` for the target it was given for; one that fails is gone.
    pub(super) fn spend(
        &self,
        session_id: &str,
        fp: u64,
        digest: Option<&str>,
        still_ok: impl FnOnce(&str) -> bool,
    ) -> bool {
        let key = (session_id.to_string(), fp);
        let grant = {
            let mut one_shot = self.one_shot.lock().unwrap_or_else(|p| p.into_inner());
            let exact = one_shot
                .get(&key)
                .is_some_and(|g| g.digest.as_deref() == digest);
            exact.then(|| one_shot.remove(&key)).flatten()
        };
        grant.is_some_and(|g| g.auto_target.is_none_or(|t| still_ok(&t)))
    }
}
