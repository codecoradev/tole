//! Approval auto mode (#995, `docs/approval-auto-mode.md`): when nobody answers
//! an approval of an opted-in `tole serve` session, one separate model call may
//! decide it, inside a class that code fixed before the call.
//!
//! Nothing but the config checks calls this yet: the queue, the worker and the serve
//! wiring follow.
//!
//! - [`eligibility`]: which call may ever be judged (code, no model);
//! - [`judge`]: the closed input, the compiled policy prompt, the strict answer.
//!
//! Every path that is not a complete, audited, in-scope allow ends denied.

use super::care::CareHandle;
use crate::config::{self, Config};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub mod eligibility;
pub mod judge;
pub mod paths;

pub use eligibility::{AutoEligibility, Candidate, SessionAuto};

/// A kind of call the judge may be asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoClass {
    /// `edit_file` on a path the owner listed.
    WorkspaceEdit,
}

impl AutoClass {
    pub fn as_str(self) -> &'static str {
        match self {
            AutoClass::WorkspaceEdit => "workspace_edit",
        }
    }

    pub fn parse(word: &str) -> Option<AutoClass> {
        (word == AutoClass::WorkspaceEdit.as_str()).then_some(AutoClass::WorkspaceEdit)
    }
}

/// The classes this version may approve automatically: NONE (decision A2, option
/// c: the mechanism ships and is reviewed first). Adding one is an owner decision
/// and a trust change that must say so in its title; no config can add one.
pub fn released() -> &'static [AutoClass] {
    &[]
}

/// The owner's settings, fixed at start-up.
#[derive(Debug, Clone)]
pub struct AutoPolicy {
    pub after: Duration,
    pub judge_timeout: Duration,
    /// `None`: the profile's advisor model, else the session's model.
    pub model: Option<String>,
    pub paths: Vec<String>,
    /// Released classes the config keeps.
    pub classes: Vec<AutoClass>,
    pub max_per_session: u32,
    pub max_per_hour: u32,
}

impl AutoPolicy {
    /// The policy of a USER config: `None` unless `[approvals.auto]` is enabled
    /// AND a profile opts in. The classes are the released ones, narrowed.
    pub fn from_config(cfg: &Config) -> Option<AutoPolicy> {
        let a = cfg.approvals.as_ref()?.auto.as_ref()?;
        if a.enabled != Some(true) || config::auto_profiles(cfg).is_empty() {
            return None;
        }
        let keep = |c: &&AutoClass| match &a.classes {
            None => true,
            Some(names) => names.iter().any(|n| n == c.as_str()),
        };
        Some(AutoPolicy {
            after: Duration::from_secs(a.after()),
            judge_timeout: Duration::from_secs(a.judge_timeout()),
            model: a
                .model
                .as_deref()
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty()),
            paths: a.paths.clone().unwrap_or_default(),
            classes: released().iter().filter(keep).copied().collect(),
            max_per_session: a.max_per_session.unwrap_or(config::DEFAULT_MAX_PER_SESSION),
            max_per_hour: a.max_per_hour.unwrap_or(config::DEFAULT_MAX_PER_HOUR),
        })
    }
}

/// The running auto mode of one process: the policy and the kill switch.
#[derive(Debug)]
pub struct AutoMode {
    pub policy: AutoPolicy,
    /// Only ever goes from on to off (decision A17).
    on: AtomicBool,
}

impl AutoMode {
    pub fn new(policy: AutoPolicy) -> Arc<AutoMode> {
        Arc::new(AutoMode {
            policy,
            on: AtomicBool::new(true),
        })
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }
}

/// Why the automatic path ended as it did: a closed code, the only thing about a
/// verdict that leaves the session log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoReason {
    Allowed,
    Refused,
    Unavailable,
    Error,
    Timeout,
    Malformed,
    Budget,
    Internal,
    AuditFailed,
    SessionGone,
    Shutdown,
}

impl AutoReason {
    pub fn as_str(self) -> &'static str {
        match self {
            AutoReason::Allowed => "judge_allowed",
            AutoReason::Refused => "judge_refused",
            AutoReason::Unavailable => "judge_unavailable",
            AutoReason::Error => "judge_error",
            AutoReason::Timeout => "judge_timeout",
            AutoReason::Malformed => "judge_malformed",
            AutoReason::Budget => "judge_budget",
            AutoReason::Internal => "judge_internal",
            AutoReason::AuditFailed => "audit_failed",
            AutoReason::SessionGone => "session_gone",
            AutoReason::Shutdown => "shutdown",
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/approval_auto_policy_tests.rs"]
mod policy_tests;
