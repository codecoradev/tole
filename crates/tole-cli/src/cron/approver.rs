//! The unattended approver of a cron agent run (moved out of `agent.rs`,
//! #1251 size ratchet): the job's allow list, else park (serve) or refuse.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tole_core::approval::{
    pattern_verdict, AllowlistApprover, Approver, PatternVerdict, ToolRequest, Verdict, DENY_PREFIX,
};
use tole_core::ledger::Job;
use tole_core::tool::Risk;

use crate::approvals::{ApprovalQueue, QueueApprover};

enum Inner {
    Allow(AllowlistApprover),
    Queue(QueueApprover),
}

/// The unattended approver: the job's allowlist, else park (serve) or
/// refuse (standalone). With a profile, a Write is auto-approved only when
/// the job's AND the profile's allow lists both cover it. Remembers whether
/// anything was refused.
pub struct CronApprover {
    inner: Inner,
    /// `[job, profile]` allowlists, both required (profiled jobs only).
    both: Option<[AllowlistApprover; 2]>,
    /// The deny patterns of the job's and the profile's lists: final.
    denies: Vec<String>,
    refused: Arc<AtomicBool>,
}

impl CronApprover {
    pub fn refused(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.refused)
    }
}

impl Approver for CronApprover {
    fn decide(&self, req: &ToolRequest<'_>) -> Verdict {
        if req.risk == Risk::ReadOnly {
            return Verdict::Allow;
        }
        if pattern_verdict(&self.denies, req) == PatternVerdict::Deny {
            self.refused.store(true, Ordering::SeqCst);
            return Verdict::Deny;
        }
        if let Some(lists) = &self.both {
            if lists.iter().all(|a| a.decide(req) == Verdict::Allow) {
                return Verdict::Allow;
            }
        }
        let v = match &self.inner {
            Inner::Allow(a) => a.decide(req),
            Inner::Queue(q) => q.decide(req),
        };
        if v == Verdict::Deny {
            self.refused.store(true, Ordering::SeqCst);
        }
        v
    }

    fn interactive(&self) -> bool {
        false
    }
}

/// Builds the approver for one run of `job` in session `session_id`;
/// `profile_allow` is the job's profile's allow list, if it has a profile.
pub fn approver(
    job: &Job,
    profile_allow: Option<&[String]>,
    queue: Option<&Arc<ApprovalQueue>>,
    session_id: &str,
    session_path: &Path,
) -> CronApprover {
    let job_allow = crate::cron::setup::list(job, "allow");
    // With a profile the allowlists are checked together in `decide`; the
    // inner approver then allows nothing on its own (park or refuse).
    // Every deny of either list refuses before the queue can park the call (#1546).
    let denies = job_allow.iter().chain(profile_allow.into_iter().flatten());
    let denies = denies
        .filter(|p| p.starts_with(DENY_PREFIX))
        .cloned()
        .collect();
    let (allow, both) = match profile_allow {
        Some(p) => (
            Vec::new(),
            Some([
                AllowlistApprover::allow_only(job_allow),
                AllowlistApprover::allow_only(p.to_vec()),
            ]),
        ),
        None => (job_allow, None),
    };
    let inner = match queue {
        Some(q) => Inner::Queue(QueueApprover::new(
            allow,
            Arc::clone(q),
            session_id,
            session_path.to_path_buf(),
        )),
        None => Inner::Allow(AllowlistApprover::allow_only(allow)),
    };
    CronApprover {
        inner,
        both,
        denies,
        refused: Arc::new(AtomicBool::new(false)),
    }
}
