//! The timer of auto mode (#995) and the order in which a verdict takes effect:
//! reserve, ask, lock the log, claim, AUDIT, settle, record the outcome, unlock,
//! resume. An allow that was not recorded is never applied. Lock order: the log,
//! then the queue, as in a turn. The thread exists only while auto mode is
//! installed; a provider call never runs under a queue lock.

use super::judge::{self, Factory, Judged};
use super::{AutoReason, Finished, JudgeJob};
use crate::approvals::{now_ms, ApprovalQueue};
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use tole_core::register::RegisterWrite;
use tole_core::storage::{Commit, Storage, UsageRecord};

/// Why the session log could not be used.
#[derive(Debug)]
pub enum LogError {
    /// The session is no longer live in this process: nothing could resume.
    Gone,
    Failed(String),
}

impl std::fmt::Display for LogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LogError::Gone => write!(f, "the session is not live"),
            LogError::Failed(e) => write!(f, "{e}"),
        }
    }
}

/// What the worker needs from serve.
pub trait AutoHost: Send + Sync {
    /// Run `write` on the live session's log, under its lock.
    fn with_log(
        &self,
        job: &JudgeJob,
        write: &mut dyn FnMut(&mut dyn Storage) -> Result<(), String>,
    ) -> Result<(), LogError>;
    /// The judge's provider and the name of its model.
    fn judge(&self, job: &JudgeJob, timeout: Duration) -> Result<(Factory, String), String>;
    /// Continue the session, as after a person's allow. Returns when the turn
    /// settled or could not start.
    fn resume(&self, job: &JudgeJob);
}

/// One job, as its thread runs it.
type Work = Box<dyn FnOnce() + Send>;

/// The timer: every `tick` the entries that are due get one thread each (their
/// number is capped by the policy). Ends, and waits for them, when `stop` is set.
pub fn spawn(
    queue: Arc<ApprovalQueue>,
    host: Arc<dyn AutoHost>,
    stop: Arc<AtomicBool>,
    tick: Duration,
) -> JoinHandle<()> {
    spawn_with(queue, host, stop, tick, |work| {
        std::thread::Builder::new().spawn(work)
    })
}

/// [`spawn`] with the way a job gets its thread, which the system can refuse. The
/// entry is then left to a person, and the timer goes on.
pub(super) fn spawn_with(
    queue: Arc<ApprovalQueue>,
    host: Arc<dyn AutoHost>,
    stop: Arc<AtomicBool>,
    tick: Duration,
    start: impl Fn(Work) -> std::io::Result<JoinHandle<()>> + Send + 'static,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut running: Vec<JoinHandle<()>> = Vec::new();
        while !stop.load(Ordering::SeqCst) {
            for job in queue.claim_due() {
                let id = job.id.clone();
                let (q, host, stop) = (Arc::clone(&queue), Arc::clone(&host), Arc::clone(&stop));
                match start(Box::new(move || run_job(&q, &*host, &job, &stop))) {
                    Ok(thread) => running.push(thread),
                    Err(e) => {
                        eprintln!("tole serve: approval {id}: no thread for its review: {e}");
                        queue.human_only(&id, "no_thread");
                    }
                }
            }
            running.retain(|t| !t.is_finished());
            crate::webhook_out::sleep_unless(&stop, tick);
        }
        for t in running {
            let _ = t.join();
        }
    })
}

/// One entry from claim to resume. A panic anywhere ends denied.
pub fn run_job(queue: &ApprovalQueue, host: &dyn AutoHost, job: &JudgeJob, stop: &AtomicBool) {
    let applied = catch_unwind(AssertUnwindSafe(|| decide(queue, host, job, stop)));
    let allowed = applied.unwrap_or_else(|_| {
        // Still pending: denied. A claim already taken is used, not taken again.
        queue.claim_commit(&job.id);
        queue.finish_auto(&job.id, Err(AutoReason::Internal));
        queue.revoke_auto(&job.id);
        false
    });
    if allowed {
        let _ = catch_unwind(AssertUnwindSafe(|| host.resume(job)));
        // What the resumed turn did not replay is not left for a later one.
        queue.revoke_auto(&job.id);
    }
}

/// True when the call was allowed and must be resumed.
fn decide(queue: &ApprovalQueue, host: &dyn AutoHost, job: &JudgeJob, stop: &AtomicBool) -> bool {
    let mut model = String::new();
    let judged = match ask(queue, host, job, stop, &mut model) {
        Some(j) => j,
        None => return false,
    };
    let key = format!("approval_{}", job.id);
    let mut reason = judged.reason;
    let (mut claimed, mut done) = (false, None);
    // One hold of the session's log from the claim to the outcome. A running turn
    // can keep the log for minutes, so the claim is taken only once it is ours: a
    // person who answers meanwhile wins, and their record is written after ours.
    let wrote = host.with_log(job, &mut |log| {
        claimed = queue.claim_commit(&job.id);
        if !claimed {
            // The verdict is dropped, but its tokens were spent.
            return match &judged.usage {
                Some(u) => put(log, Commit::new(), Some(u)),
                None => Ok(()),
            };
        }
        // An allow counts only while the server runs: one that arrives during the
        // shutdown could not be carried out.
        if reason == AutoReason::Allowed && stop.load(Ordering::SeqCst) {
            reason = AutoReason::Shutdown;
        }
        let audit = verdict_register(job, &judged, reason, &model);
        let first = Commit::new().register(RegisterWrite::set("fact", &*key, audit.clone()));
        put(log, first, judged.usage.as_ref())?;
        let verdict = match reason {
            AutoReason::Allowed => Ok(()),
            other => Err(other),
        };
        let end = queue.finish_auto(&job.id, verdict);
        done = Some(end);
        let _ = put(log, outcome(job, &key, end, audit), None);
        Ok(())
    });
    if let Err(e) = wrote {
        // Nothing was allowed or announced yet. A deny stands without its
        // record; an allow does not.
        eprintln!("tole serve: automatic verdict not recorded, denied: {e}");
        let why = match (reason, e) {
            (AutoReason::Allowed, LogError::Gone) => AutoReason::SessionGone,
            (AutoReason::Allowed, LogError::Failed(_)) => AutoReason::AuditFailed,
            (other, _) => other,
        };
        if claimed || queue.claim_commit(&job.id) {
            queue.finish_auto(&job.id, Err(why));
        }
        return false;
    }
    // Ids and codes only: no path, no text of the call or of the judge.
    let word = done.map_or("late, dropped", Finished::as_str);
    eprintln!(
        "tole serve: approval {} of session/{}: automatic verdict {} ({word})",
        job.id,
        job.session_id,
        reason.as_str()
    );
    done == Some(Finished::Applied) && reason == AutoReason::Allowed
}

/// What became of a recorded verdict. One that took no effect does not stay in the
/// log as a decision: a person's own record comes later, under the same key.
fn outcome(job: &JudgeJob, key: &str, end: Finished, mut audit: Value) -> Commit {
    let at = json!({"approvalId": job.id, "outcome": end.as_str(), "atMs": now_ms()});
    let c = Commit::new().register(RegisterWrite::set("fact", format!("{key}_outcome"), at));
    if end == Finished::Applied {
        return c;
    }
    audit["decision"] = json!("none");
    c.register(RegisterWrite::set("fact", key, audit))
}

/// The judge's answer, or `None` when the entry was left to a person.
fn ask(
    queue: &ApprovalQueue,
    host: &dyn AutoHost,
    job: &JudgeJob,
    stop: &AtomicBool,
    model: &mut String,
) -> Option<Judged> {
    let no = |reason| {
        Some(Judged {
            reason,
            answer: None,
            usage: None,
            latency: Duration::ZERO,
        })
    };
    if !job.within_budget {
        return no(AutoReason::Budget);
    }
    // One verdict per call and session, across restarts: written BEFORE the
    // judge is asked, so a crash cannot buy a second opinion.
    let key = format!("approval_auto_{}", job.call_digest);
    let mut seen = false;
    let reserved = host.with_log(job, &mut |log| {
        seen = log.get_register("fact", &key).is_some();
        if seen {
            return Ok(());
        }
        let value = json!({"approvalId": job.id, "atMs": now_ms()});
        let write = RegisterWrite::set("fact", key.as_str(), value);
        put(log, Commit::new().register(write), None)
    });
    match reserved {
        Ok(()) if seen => {
            queue.human_only(&job.id, "already_judged");
            return None;
        }
        Ok(()) => {}
        Err(LogError::Gone) => return no(AutoReason::SessionGone),
        Err(LogError::Failed(e)) => {
            eprintln!("tole serve: automatic review not started: {e}");
            return no(AutoReason::AuditFailed);
        }
    }
    let timeout = match queue.auto_mode() {
        Some(m) => m.policy.judge_timeout,
        None => return no(AutoReason::Internal),
    };
    let Ok((factory, name)) = host.judge(job, timeout) else {
        return no(AutoReason::Unavailable);
    };
    // Both uses of the log above can wait for a running turn. The edit leaves the
    // process only if it is still to be judged, and is still free of secrets: the
    // set of known ones may have grown while the call waited.
    if !queue.still_wanted(&job.id) {
        return None;
    }
    if !job
        .candidate
        .input
        .is_clean(&crate::approvals::egress_secrets())
    {
        queue.human_only(&job.id, "secret_shape");
        return None;
    }
    *model = name;
    Some(judge::ask(factory, &job.candidate.input, timeout, stop))
}

fn put(log: &mut dyn Storage, mut c: Commit, usage: Option<&Value>) -> Result<(), String> {
    if let Some(usage) = usage {
        c = c.usage(usage_row(log, usage));
    }
    log.commit(c).map(|_| ()).map_err(|e| e.to_string())
}

/// The judge's tokens are the session's (A10), tagged with their role.
fn usage_row(log: &dyn Storage, usage: &Value) -> UsageRecord {
    let last = log.entries().last();
    UsageRecord {
        id: String::new(),
        entry_id: last.map(|e| e.id.clone()).unwrap_or_default(),
        usage: usage.clone(),
        cost_usd: None,
    }
}

/// `fact/approval_<id>`: the person's register, plus what the judge saw and said.
fn verdict_register(job: &JudgeJob, j: &Judged, reason: AutoReason, model: &str) -> Value {
    let allow = reason == AutoReason::Allowed;
    let mut v = json!({
        "decision": if allow { "allow" } else { "deny" },
        "tool": job.tool,
        "approvalId": job.id,
        "decidedAtMs": now_ms(),
        "source": "auto",
        "phase": "judge_verdict",
        "class": job.candidate.class.as_str(),
        "reasonCode": reason.as_str(),
        "inputHash": job.candidate.input.hash(),
        "callDigest": job.call_digest,
        "latencyMs": j.latency.as_millis() as u64,
    });
    let set = crate::approvals::egress_secrets();
    if !model.is_empty() {
        v["judgeModel"] = json!(set.redact(model));
    }
    if let Some(a) = &j.answer {
        v["verdict"] = json!(if a.allow { "allow" } else { "deny" });
        v["confidence"] = json!(a.confidence);
        let clean: String = set
            .redact(&a.reason)
            .chars()
            .map(|c| if judge::is_hidden(c) { ' ' } else { c })
            .take(judge::MAX_REASON_CHARS)
            .collect();
        v["reason"] = json!(clean);
    }
    v
}
