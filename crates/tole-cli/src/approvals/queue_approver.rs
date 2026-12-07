//! The serve-face approver (moved out of `approvals.rs`, #1251 size ratchet).

use super::{call_fingerprint, ApprovalQueue};
use crate::approvals::care::CareHandle;
use std::sync::Arc;
use tole_core::approval::{AllowlistApprover, Approver, ToolRequest, Verdict};
use tole_core::tool::Risk;

/// The serve-face approver (issue #200): pre-authorized patterns behave
/// exactly like `AllowlistApprover` (`--allow`, `--trust`); anything
/// else is queued and denied — the turn settles resumably, a remote
/// operator decides, and the ALLOW one-shot lets the replayed guarded
/// effect execute. Destructive stays structurally unreachable (the
/// registry skips Destructive tools for non-interactive approvers).
pub struct QueueApprover {
    allow_only: AllowlistApprover,
    queue: Arc<ApprovalQueue>,
    session_id: String,
    storage_path: std::path::PathBuf,
    /// The session's care (#1378): at `Configured`, the allow list above is
    /// in force; stricter, it is not applied and every non-read-only call asks.
    care: CareHandle,
}

impl QueueApprover {
    pub fn new(
        allow_patterns: Vec<String>,
        queue: Arc<ApprovalQueue>,
        session_id: impl Into<String>,
        storage_path: std::path::PathBuf,
    ) -> Self {
        Self {
            allow_only: AllowlistApprover::allow_only(allow_patterns),
            queue,
            session_id: session_id.into(),
            storage_path,
            care: CareHandle::default(),
        }
    }

    /// Share the session's care level, so a route can tighten it while the
    /// session runs. It only ever skips the allow list, never adds to it.
    pub fn with_care(mut self, care: CareHandle) -> Self {
        self.care = care;
        self
    }
}

impl Approver for QueueApprover {
    fn decide(&self, req: &ToolRequest<'_>) -> Verdict {
        if self.care.allow_list_applies() && self.allow_only.decide(req) == Verdict::Allow {
            return Verdict::Allow;
        }
        if req.risk == Risk::ReadOnly {
            return Verdict::Allow;
        }
        let fp = call_fingerprint(req.tool, req.input);
        if self.queue.take_one_shot(&self.session_id, fp) {
            return Verdict::Allow;
        }
        self.queue.queue_entry_with_summary(
            &self.session_id,
            req.tool,
            &req.description,
            fp,
            self.storage_path.clone(),
            Some(req.action_summary()),
        );
        // Fail closed (#84): the turn settles ApprovalRequired — the
        // remote decision resumes it.
        Verdict::Deny
    }

    fn interactive(&self) -> bool {
        false
    }
}
