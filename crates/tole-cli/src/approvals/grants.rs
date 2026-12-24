//! The one-shot grants of an allow: given in the transition that settles an entry, spent
//! once by the replayed call (split out of `approvals.rs`, #1251 size ratchet).

use super::ApprovalQueue;

/// A granted one-shot.
pub(super) struct OneShot {
    /// When (unix milliseconds), for the stale sweep.
    pub(super) granted: u64,
    /// The approved call's digest, which a take must match.
    pub(super) digest: Option<String>,
}

impl ApprovalQueue {
    /// Consume a one-shot approval for a replayed call (exactly once,
    /// and only for the SAME session that queued it), only when `digest`
    /// equals the approved call's own (#1548); a mismatch leaves it.
    pub(crate) fn take_one_shot(&self, session_id: &str, fp: u64, digest: Option<&str>) -> bool {
        let mut one_shot = self.one_shot.lock().unwrap_or_else(|p| p.into_inner());
        let key = (session_id.to_string(), fp);
        let exact = one_shot
            .get(&key)
            .is_some_and(|g| g.digest.as_deref() == digest);
        exact && one_shot.remove(&key).is_some()
    }
}
