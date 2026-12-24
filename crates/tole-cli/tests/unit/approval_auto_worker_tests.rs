//! #995: the worker's order (reserve, ask, claim, audit, settle, resume) and that
//! every way it can go wrong ends denied, with no grant and no resume.

use super::judge::{Factory, MAX_REASON_CHARS};
use super::tests::{claimed, edit, edit_text, mode, mode_with, Rig};
use super::worker::{run_job, spawn, spawn_with, AutoHost, LogError};
use super::*;
use crate::approvals::{approval_json, ApprovalStatus, DecisionOutcome};
use serde_json::{json, Value};
use std::sync::atomic::AtomicUsize;
use tole_core::approval::Verdict;
use tole_core::entry::Entry;
use tole_core::provider::{Provider, ProviderError, ProviderOutput};
use tole_core::storage::{JsonlStorage, Storage};

#[path = "approval_auto_race_tests.rs"]
mod race_tests;

type Hook = Option<Box<dyn Fn() + Send + Sync>>;
type Reply = Arc<dyn Fn(&[Entry]) -> Result<ProviderOutput, ProviderError> + Send + Sync>;

struct Stub(Reply);

impl Provider for Stub {
    fn complete(&mut self, t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        (self.0)(t)
    }
    fn last_usage(&self) -> Option<Value> {
        Some(json!({"prompt_tokens": 7, "completion_tokens": 3}))
    }
}

struct Host {
    log: Mutex<JsonlStorage>,
    reply: Result<Reply, String>,
    /// Fail the n-th use of the log (0 = the reservation, 1 = the audit).
    fail_at: Option<usize>,
    gone: bool,
    uses: AtomicUsize,
    asked: AtomicUsize,
    resumed: AtomicUsize,
    /// Called with the number of the use, before the log is locked.
    before_log: Option<Box<dyn Fn(usize) + Send + Sync>>,
    before_judge: Hook,
    /// See `race_tests::Slow`.
    slow: Hook,
}

impl AutoHost for Host {
    fn with_log(
        &self,
        _: &JudgeJob,
        write: &mut dyn FnMut(&mut dyn Storage) -> Result<(), String>,
    ) -> Result<(), LogError> {
        if self.gone {
            return Err(LogError::Gone);
        }
        let n = self.uses.fetch_add(1, Ordering::SeqCst);
        if self.fail_at == Some(n) {
            return Err(LogError::Failed("disk full".into()));
        }
        if let Some(f) = &self.before_log {
            f(n);
        }
        let mut log = self.log.lock().unwrap();
        match &self.slow {
            None => write(&mut *log),
            Some(hook) => write(&mut race_tests::Slow {
                log: &mut log,
                hook: &**hook,
            }),
        }
        .map_err(LogError::Failed)
    }

    fn judge(&self, _: &JudgeJob, _: Duration) -> Result<(Factory, String), String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if let Some(f) = &self.before_judge {
            f();
        }
        let reply = self.reply.clone()?;
        let make: Factory = Box::new(move || Ok(Box::new(Stub(reply))));
        Ok((make, "judge-m".into()))
    }

    fn resume(&self, _: &JudgeJob) {
        self.resumed.fetch_add(1, Ordering::SeqCst);
    }
}

fn host(r: &Rig, reply: impl Fn(&[Entry]) -> String + Send + Sync + 'static) -> Host {
    let reply: Reply = Arc::new(move |t| Ok(ProviderOutput::Final { text: reply(t) }));
    raw_host(r, Ok(reply))
}

fn raw_host(r: &Rig, reply: Result<Reply, String>) -> Host {
    let log = JsonlStorage::create(r.dir.path(), "s1", None).unwrap();
    Host {
        log: Mutex::new(log),
        reply,
        fail_at: None,
        gone: false,
        uses: AtomicUsize::new(0),
        asked: AtomicUsize::new(0),
        resumed: AtomicUsize::new(0),
        before_log: None,
        before_judge: None,
        slow: None,
    }
}

fn answer(verdict: &str, confidence: &str, reason: &str) -> String {
    json!({"verdict": verdict, "confidence": confidence, "reason": reason}).to_string()
}

fn allow(_: &[Entry]) -> String {
    answer("allow", "high", "a typo")
}

impl Host {
    fn fact(&self, key: &str) -> Option<Value> {
        // A panic of the worker poisons it; serve reads on too.
        let log = self.log.lock().unwrap_or_else(|p| p.into_inner());
        log.get_register("fact", key).cloned()
    }
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
    fn resumed(&self) -> usize {
        self.resumed.load(Ordering::SeqCst)
    }
}

static GO: AtomicBool = AtomicBool::new(false);

/// Runs the job and asserts the one denied end every failure shares.
fn denied(r: &Rig, h: &Host, job: &JudgeJob, stop: bool, reason: &str) {
    let seen = r.events();
    run_job(&r.queue, h, job, &AtomicBool::new(stop));
    assert_eq!(r.status(&job.id), ApprovalStatus::Denied, "{reason}");
    let row = approval_json(&r.queue.list(None)[0]);
    assert_eq!(row["decidedBy"], "auto");
    assert_eq!(row["autoReason"], reason);
    assert_eq!(h.resumed(), 0);
    let told = seen.lock().unwrap().clone();
    let auto = Some(DecidedBy::Auto);
    assert_eq!(told, [("denied".to_string(), auto)], "never approved");
    if let Some(v) = h.fact(&format!("approval_{}", job.id)) {
        assert_eq!(v["decision"], "deny", "{v}");
        assert_eq!(v["reasonCode"], reason, "{v}");
    }
    assert_eq!(r.decide(&edit("docs/a.md")), Verdict::Deny, "no grant");
}

#[test]
fn an_allow_is_recorded_first_then_applied_once_and_resumed() {
    let r = Rig::new(mode());
    let input = edit("docs/a.md");
    let job = claimed(&r, &input);
    let key = format!("approval_{}", job.id);
    let h = host(&r, |t| {
        // The one message, and nothing of the session.
        assert_eq!(t.len(), 1);
        assert!(t[0].payload["text"].as_str().unwrap().contains("teh"));
        answer("allow", "high", "a typo")
    });
    let seen = r.events();
    run_job(&r.queue, &h, &job, &GO);
    assert_eq!(r.status(&job.id), ApprovalStatus::Approved);
    assert_eq!(h.resumed(), 1);
    assert_eq!(seen.lock().unwrap().len(), 1);
    let v = h.fact(&key).unwrap();
    for (k, want) in [
        ("decision", "allow"),
        ("source", "auto"),
        ("phase", "judge_verdict"),
        ("class", "workspace_edit"),
        ("judgeModel", "judge-m"),
        ("verdict", "allow"),
        ("confidence", "high"),
        ("reason", "a typo"),
        ("inputHash", &job.candidate.input.hash()),
    ] {
        assert_eq!(v[k], want, "{k}");
    }
    let outcome = h.fact(&format!("{key}_outcome")).unwrap();
    assert_eq!(outcome["outcome"], "applied");
    let log = h.log.lock().unwrap();
    let usage = log.usages().last().unwrap().usage.clone();
    assert_eq!(usage["role"], "judge");
    assert_eq!(usage["prompt_tokens"], 7);
    // The session's context figure does not count the judge's prompt.
    let context = tole_core::turn::compaction::last_prompt_tokens(&*log);
    assert_eq!(context, None);
    drop(log);
    // The stub's resume replayed nothing: the grant does not outlive it.
    assert_eq!(r.decide(&input), Verdict::Deny);
}

#[test]
fn every_bad_answer_ends_denied() {
    let twice = format!("{0} {0}", answer("allow", "high", "x"));
    let wordy = answer("allow", "high", &"x".repeat(MAX_REASON_CHARS + 1));
    let cases = [
        (answer("deny", "high", "no"), "judge_refused"),
        (answer("allow", "medium", "maybe"), "judge_refused"),
        (answer("allow", "low", "?"), "judge_refused"),
        ("allow".into(), "judge_malformed"),
        (String::new(), "judge_malformed"),
        (twice, "judge_malformed"),
        (wordy, "judge_malformed"),
    ];
    for (text, reason) in cases {
        let r = Rig::new(mode());
        let job = claimed(&r, &edit("docs/a.md"));
        denied(&r, &host(&r, move |_| text.clone()), &job, false, reason);
    }
}

#[test]
fn every_failure_of_the_call_ends_denied() {
    let error: Reply = Arc::new(|_| Err(ProviderError("http 500".into())));
    let tool: Reply = Arc::new(|_| {
        Ok(ProviderOutput::ToolCall {
            tool: "edit_file".into(),
            input: json!({}),
        })
    });
    let panics: Reply = Arc::new(|_| panic!("judge stub"));
    let cases = [
        (Err("no key".to_string()), "judge_unavailable"),
        (Ok(error), "judge_error"),
        (Ok(tool), "judge_malformed"),
        (Ok(panics), "judge_internal"),
    ];
    for (reply, reason) in cases {
        let r = Rig::new(mode());
        let job = claimed(&r, &edit("docs/a.md"));
        denied(&r, &raw_host(&r, reply), &job, false, reason);
    }
    // Slower than its time: the late allow is worth nothing.
    let r = Rig::new(mode_with(|p| p.judge_timeout = Duration::from_millis(150)));
    let job = claimed(&r, &edit("docs/a.md"));
    let h = host(&r, |t| {
        std::thread::sleep(Duration::from_millis(600));
        allow(t)
    });
    denied(&r, &h, &job, false, "judge_timeout");
}

#[test]
fn a_shutdown_a_spent_budget_and_a_gone_session_end_denied() {
    let r = Rig::new(mode());
    let job = claimed(&r, &edit("docs/a.md"));
    denied(&r, &host(&r, allow), &job, true, "shutdown");

    let r = Rig::new(mode_with(|p| p.max_per_session = 0));
    let job = claimed(&r, &edit("docs/a.md"));
    let h = host(&r, allow);
    denied(&r, &h, &job, false, "judge_budget");
    assert_eq!(h.asked(), 0, "not asked");

    let r = Rig::new(mode());
    let job = claimed(&r, &edit("docs/a.md"));
    let mut h = host(&r, allow);
    h.gone = true;
    denied(&r, &h, &job, false, "session_gone");
}

/// The log fails at the reservation (nobody is asked) or at the verdict: an allow
/// that was not recorded is a denial and was never announced as anything else.
#[test]
fn an_allow_that_cannot_be_recorded_ends_denied() {
    for (at, asked) in [(0, 0), (1, 1)] {
        let r = Rig::new(mode());
        let job = claimed(&r, &edit("docs/a.md"));
        let mut h = host(&r, allow);
        h.fail_at = Some(at);
        denied(&r, &h, &job, false, "audit_failed");
        assert_eq!(h.asked(), asked);
    }
}

/// A person answers while the judge is thinking: they win, whatever it says.
#[test]
fn a_person_wins_over_a_judge_in_flight() {
    for (human, word) in [(true, "approved"), (false, "denied")] {
        let r = Rig::new(mode());
        let input = edit("docs/a.md");
        let job = claimed(&r, &input);
        let (queue, id) = (Arc::clone(&r.queue), job.id.clone());
        let h = host(&r, move |t| {
            queue.decide(&id, human);
            allow(t)
        });
        let seen = r.events();
        run_job(&r.queue, &h, &job, &GO);
        let by = Some(DecidedBy::Human);
        assert_eq!(*seen.lock().unwrap(), [(word.to_string(), by)]);
        assert_eq!(h.resumed(), 0);
        assert!(h.fact(&format!("approval_{}", job.id)).is_none());
        assert_eq!(h.log.lock().unwrap().usages().len(), 1, "tokens counted");
        assert_eq!(r.decide(&input) == Verdict::Allow, human);
    }
}

/// The reservation is in the session log, so a restart buys no second opinion.
#[test]
fn a_call_that_was_judged_before_a_restart_waits_for_a_person() {
    let r = Rig::new(mode());
    let input = edit("docs/a.md");
    let job = claimed(&r, &input);
    let h = host(&r, |_| answer("deny", "high", "no"));
    run_job(&r.queue, &h, &job, &GO);
    assert_eq!(h.asked(), 1);
    let after = Rig::new(mode());
    let again = claimed(&after, &input);
    run_job(&after.queue, &h, &again, &GO);
    assert_eq!(h.asked(), 1);
    assert_eq!(after.status(&again.id), ApprovalStatus::Pending);
    assert_eq!(after.never(&again.id), Some("already_judged"));
}

/// The judge's words are redacted and stay in the session log.
#[test]
fn the_judges_reason_is_redacted_and_never_leaves_the_log() {
    let key = format!("ghp_{}", "aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bC1dE3fG5");
    let r = Rig::new(mode());
    let job = claimed(&r, &edit("docs/a.md"));
    let text = answer("deny", "high", &format!("CANARY-WORD {key} \u{202e}"));
    let h = host(&r, move |_| text.clone());
    run_job(&r.queue, &h, &job, &GO);
    let v = h.fact(&format!("approval_{}", job.id)).unwrap();
    let kept = v["reason"].as_str().unwrap();
    assert!(kept.contains("CANARY-WORD"), "{kept}");
    assert!(!kept.contains(&key) && !kept.contains('\u{202e}'), "{kept}");
    let row = approval_json(&r.queue.list(None)[0]).to_string();
    assert!(!row.contains("CANARY-WORD"), "{row}");
    assert!(!format!("{job:?}").contains("teh"), "no text in Debug");
}

/// The timer end to end: due entries are judged once, on their own threads, and
/// the thread ends with the server.
#[test]
fn the_timer_judges_what_is_due_and_stops() {
    let r = Rig::new(mode_with(|p| p.after = Duration::from_millis(200)));
    let id = r.ask(&edit("docs/a.md"));
    let other = r.ask(&edit("src.rs"));
    let h = Arc::new(host(&r, allow));
    let stop = Arc::new(AtomicBool::new(false));
    let as_host: Arc<dyn AutoHost> = Arc::clone(&h) as _;
    let tick = Duration::from_millis(10);
    let t = spawn(Arc::clone(&r.queue), as_host, Arc::clone(&stop), tick);
    crate::test_dir::wait_until(Duration::from_secs(20), "the verdict", || h.resumed() == 1);
    std::thread::sleep(Duration::from_millis(60));
    stop.store(true, Ordering::SeqCst);
    t.join().unwrap();
    assert_eq!(h.asked(), 1);
    assert_eq!(r.status(&id), ApprovalStatus::Approved);
    assert_eq!(r.status(&other), ApprovalStatus::Pending);
}

/// The system refuses a thread: that entry is a person's, its row announces nothing,
/// and the timer still judges the next one.
#[test]
fn a_refused_thread_leaves_the_entry_to_a_person_and_the_timer_running() {
    let r = Rig::new(mode_with(|p| p.after = Duration::from_millis(50)));
    let id = r.ask(&edit("docs/a.md"));
    let h = Arc::new(host(&r, allow));
    let stop = Arc::new(AtomicBool::new(false));
    let as_host: Arc<dyn AutoHost> = Arc::clone(&h) as _;
    let tick = Duration::from_millis(10);
    let calls = AtomicUsize::new(0);
    let queue = Arc::clone(&r.queue);
    let t = spawn_with(queue, as_host, Arc::clone(&stop), tick, move |work| {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(std::io::ErrorKind::WouldBlock.into());
        }
        std::thread::Builder::new().spawn(work)
    });
    let wait = |what, f: &dyn Fn() -> bool| {
        crate::test_dir::wait_until(Duration::from_secs(20), what, f);
    };
    wait("the refusal", &|| r.never(&id) == Some("no_thread"));
    let row = approval_json(&r.queue.list(None)[0]);
    assert_eq!(row["status"], "pending");
    assert!(row.get("autoResolvesAtMs").is_none(), "{row}");
    let next = r.ask(&edit("notes.txt"));
    wait("the next verdict", &|| h.resumed() == 1);
    stop.store(true, Ordering::SeqCst);
    t.join().unwrap();
    assert_eq!(h.asked(), 1);
    assert_eq!(r.status(&next), ApprovalStatus::Approved);
}

/// A panic on the worker's own thread, before the claim or between the record of an allow
/// and its effect, ends denied: `run_job` returns and nothing resumes.
#[test]
fn a_panic_of_the_worker_ends_denied() {
    let r = Rig::new(mode());
    let job = claimed(&r, &edit("docs/a.md"));
    let mut h = host(&r, allow);
    h.before_judge = Some(Box::new(|| panic!("host stub")));
    denied(&r, &h, &job, false, "judge_internal");

    let r = Rig::new(mode());
    let input = edit("docs/a.md");
    let job = claimed(&r, &input);
    let mut h = host(&r, allow);
    h.slow = Some(Box::new(|| panic!("log stub")));
    let seen = r.events();
    run_job(&r.queue, &h, &job, &GO);
    assert_eq!(r.status(&job.id), ApprovalStatus::Denied);
    let row = approval_json(&r.queue.list(None)[0]);
    assert_eq!(row["autoReason"], "judge_internal");
    let auto = Some(DecidedBy::Auto);
    assert_eq!(*seen.lock().unwrap(), [("denied".to_string(), auto)]);
    assert_eq!((h.asked(), h.resumed()), (1, 0));
    assert_eq!(r.decide(&input), Verdict::Deny, "no grant");
    // The record stands without an outcome: the verdict was not applied.
    let key = format!("approval_{}", job.id);
    assert_eq!(h.fact(&key).unwrap()["decision"], "allow");
    assert!(h.fact(&format!("{key}_outcome")).is_none());
}

/// The timer does not sleep out its tick when the server stops: with a short grace
/// period the end would not be a clean one.
#[test]
fn the_timer_notices_a_stop_within_its_tick() {
    let r = Rig::new(mode());
    let h: Arc<dyn AutoHost> = Arc::new(host(&r, allow));
    let stop = Arc::new(AtomicBool::new(false));
    let tick = Duration::from_secs(3600);
    let t = spawn(Arc::clone(&r.queue), h, Arc::clone(&stop), tick);
    std::thread::sleep(Duration::from_millis(100));
    stop.store(true, Ordering::SeqCst);
    let long = Duration::from_secs(20);
    crate::test_dir::wait_until(long, "the end of the timer", || t.is_finished());
    t.join().unwrap();
}
