//! The serve-face approver (moved out of `approvals.rs`, #1251 size ratchet).

use super::auto::{AutoEligibility, SessionAuto};
use super::{call_digest, call_fingerprint, ApprovalQueue};
use crate::approvals::care::CareHandle;
use std::sync::Arc;
use tole_core::approval::{
    pattern_verdict, AllowlistApprover, Approver, PatternVerdict, ToolRequest, Verdict,
};
use tole_core::tool::Risk;

/// The serve-face approver (issue #200): pre-authorized patterns behave
/// exactly like `AllowlistApprover` (`--allow`, `--trust`); anything
/// else is queued and denied — the turn settles resumably, a remote
/// operator decides, and the ALLOW one-shot lets the replayed guarded
/// effect execute. Destructive stays structurally unreachable (the
/// registry skips Destructive tools for non-interactive approvers).
pub struct QueueApprover {
    allow_only: AllowlistApprover,
    /// The same list, for its deny patterns: a deny refuses, never queues (#1546).
    patterns: Vec<String>,
    queue: Arc<ApprovalQueue>,
    session_id: String,
    storage_path: std::path::PathBuf,
    /// The session's care: at `Configured`, the allow list above is
    /// in force; stricter, it is not applied and every non-read-only call asks.
    care: CareHandle,
    /// Set only for an opted-in serve session (#995). Without it (a mission, a
    /// cron run, any other session) no call is ever judged automatically.
    auto: Option<SessionAuto>,
}

impl QueueApprover {
    pub fn new(
        allow_patterns: Vec<String>,
        queue: Arc<ApprovalQueue>,
        session_id: impl Into<String>,
        storage_path: std::path::PathBuf,
    ) -> Self {
        Self {
            patterns: allow_patterns.clone(),
            allow_only: AllowlistApprover::allow_only(allow_patterns),
            queue,
            session_id: session_id.into(),
            storage_path,
            care: CareHandle::default(),
            auto: None,
        }
    }

    /// Let the automatic reviewer look at this session's unanswered approvals.
    pub fn with_auto(mut self, auto: Option<SessionAuto>) -> Self {
        self.auto = auto;
        self
    }

    /// Share the session's care level, so a route can tighten it while the
    /// session runs. It only ever skips the allow list, never adds to it.
    pub fn with_care(mut self, care: CareHandle) -> Self {
        self.care = care;
        self
    }
}

impl QueueApprover {
    /// No pattern of the owner says deny or ask for this call.
    fn no_rule_covers(&self, req: &ToolRequest<'_>) -> bool {
        !matches!(
            pattern_verdict(&self.patterns, req),
            PatternVerdict::Deny | PatternVerdict::Ask
        )
    }
}

impl Approver for QueueApprover {
    fn decide(&self, req: &ToolRequest<'_>) -> Verdict {
        // A deny wins at every care level and is final, as on every other
        // face: never parked for a remote allow (#1546).
        if pattern_verdict(&self.patterns, req) == PatternVerdict::Deny {
            return Verdict::Deny;
        }
        if self.care.allow_list_applies() && self.allow_only.decide(req) == Verdict::Allow {
            return Verdict::Allow;
        }
        if req.risk == Risk::ReadOnly {
            return Verdict::Allow;
        }
        let fp = call_fingerprint(req.tool, req.input);
        let digest = call_digest(req.tool, req.input);
        // A person's grant is spent as it is; the judge's only when the call is
        // still in scope and still names the file it was judged for (#995).
        let still_ok = |target: &str| {
            let auto = self.auto.as_ref();
            let refused = self.queue.person_refused(&self.session_id, &digest, target);
            !refused
                && auto.is_some_and(|a| self.no_rule_covers(req) && a.still_eligible(req, target))
        };
        if self
            .queue
            .spend(&self.session_id, fp, Some(&digest), still_ok)
        {
            return Verdict::Allow;
        }
        let eligibility = match &self.auto {
            None => super::auto::UNATTENDED,
            Some(_) if !self.no_rule_covers(req) => AutoEligibility::Never("allow_list_rule"),
            Some(a) => a.classify(req),
        };
        let path = self.storage_path.clone();
        self.queue
            .queue_call_for(&self.session_id, req, (fp, digest), path, eligibility);
        // Fail closed (#84): the turn settles ApprovalRequired — the
        // remote decision resumes it.
        Verdict::Deny
    }

    fn interactive(&self) -> bool {
        false
    }
}
