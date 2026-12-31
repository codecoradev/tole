//! Approval auto mode (#995, `docs/approval-auto-mode.md`): when nobody answers
//! an approval of an opted-in `tole serve` session, one separate model call may
//! decide it, inside a class that code fixed before the call.
//!
//! Off by default. [`ApprovalQueue::install_auto`](super::ApprovalQueue) is called
//! only when the USER config enables it and a profile opts in; without it no entry
//! carries an [`AutoEntry`], no thread runs and nothing on the wire or in a
//! session log changes.
//!
//! - [`eligibility`]: which call may ever be judged (code, no model);
//! - [`judge`]: the closed input, the compiled policy prompt, the strict answer;
//! - `queue`: the claims and the transitions, under the queue's one lock;
//! - [`worker`]: the timer and the order audit, transition, resume.
//!
//! Every path that is not a complete, audited, in-scope allow ends denied.

use super::care::CareHandle;
use crate::config::{self, Config};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod denied;
pub mod eligibility;
pub mod judge;
pub mod paths;
mod queue;
pub mod worker;

pub(super) use denied::{marks, UNATTENDED};
pub use denied::{off_write, sealed, writes as denial_writes};
pub use eligibility::{AutoEligibility, Candidate, SessionAuto};
pub(super) use queue::trim_retained;
pub use queue::{Finished, JudgeJob};

/// How long an unfinished commit (one audit write) keeps a human decision and
/// the hard expiry away. After it the ordinary rules apply again.
pub const COMMIT_GRACE: Duration = Duration::from_secs(30);
/// Wall clock and monotonic clock may differ by this much over an entry's life;
/// more is a clock jump (or a suspended host) and the judge never runs.
pub const MAX_CLOCK_SKEW: Duration = Duration::from_secs(30);
/// How long an automatically decided entry stays listed after its decision.
pub const RETENTION: Duration = Duration::from_secs(3600);
/// At most this many of them.
pub const MAX_RETAINED: usize = 256;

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

/// The running auto mode of one process: the policy, the kill switch and the
/// per-process counters.
#[derive(Debug)]
pub struct AutoMode {
    pub policy: AutoPolicy,
    /// Only ever goes from on to off (decision A17).
    on: AtomicBool,
    spent: Mutex<Spent>,
}

#[derive(Debug, Default)]
struct Spent {
    per_session: HashMap<String, u32>,
    last_hour: VecDeque<Instant>,
    /// `(session, call digest)` pairs a judge was already asked about (A9).
    judged: HashSet<(String, String)>,
    /// `(session, key)` of what a person refused (`denied`).
    denied: HashSet<(String, String)>,
    /// Those of them that are not in the session's log yet.
    owed: HashSet<(String, String)>,
    /// Each session's one log (`None`: it had several) and whether it may be sealed.
    tracked: HashMap<String, (Option<PathBuf>, bool)>,
}

impl AutoMode {
    pub fn new(policy: AutoPolicy) -> Arc<AutoMode> {
        Arc::new(AutoMode {
            policy,
            on: AtomicBool::new(true),
            spent: Mutex::default(),
        })
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }

    fn switch_off(&self) {
        self.on.store(false, Ordering::SeqCst);
    }

    /// Takes one judge call out of both caps, or refuses it. Counted before the
    /// call and never given back, so a failing judge cannot be retried for free.
    fn charge(&self, session: &str) -> bool {
        let mut s = self.spent.lock().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        while s
            .last_hour
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(3600))
        {
            s.last_hour.pop_front();
        }
        let used = s.per_session.get(session).copied().unwrap_or(0);
        if used >= self.policy.max_per_session
            || s.last_hour.len() >= self.policy.max_per_hour as usize
        {
            return false;
        }
        s.per_session.insert(session.to_string(), used + 1);
        s.last_hour.push_back(now);
        true
    }

    /// Records that this very call was put before a judge (A9): one verdict per
    /// session and call.
    fn mark_judged(&self, session: &str, digest: &str) {
        let mut s = self.spent.lock().unwrap_or_else(|p| p.into_inner());
        s.judged.insert((session.to_string(), digest.to_string()));
    }

    fn was_judged(&self, session: &str, digest: &str) -> bool {
        let s = self.spent.lock().unwrap_or_else(|p| p.into_inner());
        s.judged
            .contains(&(session.to_string(), digest.to_string()))
    }
}

/// How an entry left `Pending`. Not an identity: serve has one credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecidedBy {
    Human,
    Auto,
    Timeout,
}

impl DecidedBy {
    pub fn as_str(self) -> &'static str {
        match self {
            DecidedBy::Human => "human",
            DecidedBy::Auto => "auto",
            DecidedBy::Timeout => "timeout",
        }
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

/// What a queue entry carries while auto mode is installed. Absent otherwise.
#[derive(Debug, Clone)]
pub struct AutoEntry {
    pub eligibility: AutoEligibility,
    /// The call's resolved target, eligible or not.
    target: Option<String>,
    /// When the judge is due, for a candidate (unix milliseconds).
    due_at_ms: u64,
    /// The monotonic twin of `created_at_ms`.
    queued: Instant,
    /// The judge was started for this entry; it is started at most once.
    judging: bool,
    /// An allow is being audited: nobody else decides meanwhile.
    committing: Option<Instant>,
    pub decided_by: Option<DecidedBy>,
    pub reason: Option<AutoReason>,
    decided: Option<Instant>,
}

impl AutoEntry {
    fn new(
        (eligibility, target): (AutoEligibility, Option<String>),
        created_at_ms: u64,
        after: Duration,
    ) -> AutoEntry {
        AutoEntry {
            eligibility,
            target,
            due_at_ms: created_at_ms.saturating_add(after.as_millis() as u64),
            queued: Instant::now(),
            judging: false,
            committing: None,
            decided_by: None,
            reason: None,
            decided: None,
        }
    }

    /// When the reviewer will look at it; `None` when it never will.
    pub fn due_at_ms(&self) -> Option<u64> {
        let waits = self.decided_by.is_none() && self.eligibility.candidate().is_some();
        waits.then_some(self.due_at_ms)
    }

    /// Past the hard expiry (`late`: the wall clock says so)? A monotonic clock
    /// that says so counts too, and so does a jump of the wall clock while the
    /// judge could still run: then the times in the entry mean nothing.
    pub(super) fn overdue(&self, late: bool, now_ms: u64, created_at_ms: u64) -> bool {
        if self.committing() {
            return false;
        }
        let mono = self.queued.elapsed();
        let wall = Duration::from_millis(now_ms.saturating_sub(created_at_ms));
        let jumped = wall.abs_diff(mono) > MAX_CLOCK_SKEW;
        late || mono > Duration::from_secs(super::EXPIRY_SECS)
            || (jumped && self.eligibility.candidate().is_some())
    }

    pub(super) fn retained(&self) -> bool {
        self.decided.is_some_and(|t| t.elapsed() < RETENTION)
    }

    pub(super) fn committing(&self) -> bool {
        self.committing.is_some_and(|t| t.elapsed() < COMMIT_GRACE)
    }

    pub(super) fn settle(&mut self, by: DecidedBy, reason: Option<AutoReason>) {
        self.decided_by = Some(by);
        self.reason = reason;
        self.decided = Some(Instant::now());
        self.committing = None;
    }

    /// The additive keys of an approval row, `GET /approvals` and the event
    /// stream alike: codes and times, never a word a model wrote.
    pub fn add_to_row(&self, row: &mut serde_json::Value, created_at_ms: u64) {
        row["expiresAtMs"] = (created_at_ms + super::EXPIRY_SECS * 1000).into();
        if let Some(at) = self.due_at_ms() {
            row["autoResolvesAtMs"] = at.into();
        }
        if let Some(by) = self.decided_by {
            row["decidedBy"] = by.as_str().into();
        }
        if let Some(r) = self.reason {
            row["autoReason"] = r.as_str().into();
        }
    }
}

/// `fact/approval_auto`: the register that records that a request turned auto
/// mode off for its session, so a later resume cannot turn it on again.
pub const OFF_REGISTER: (&str, &str) = ("fact", "approval_auto");

/// What a profile and a request say about auto mode for one session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileOptIn {
    /// The profile's advisor model, the judge's default.
    pub advisor: Option<String>,
}

#[cfg(test)]
#[path = "../../../tests/unit/approval_auto_policy_tests.rs"]
mod policy_tests;
#[cfg(test)]
#[path = "../../../tests/unit/approval_auto_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../../../tests/unit/approval_auto_worker_tests.rs"]
mod worker_tests;
