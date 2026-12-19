//! A scripted serve for the app's tests: no socket, no process.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tole_client::{
    Approval, ApprovalList, CancelReply, CareReply, CareRequest, CronJobState, CronJobs, CronRuns,
    Decision, DecisionReply, EntriesPage, Error, IndexQuery, Info, InterruptReply,
    InterruptRequest, Models, NewSession, Profiles, PromptReply, PromptRequest, SessionIndex,
    SessionOpened, SessionStatus, SkillsState, ToolsState,
};
use tole_desktop_model::ServeState;

use super::launch::{CloseOutcome, Launcher, Serve};
use crate::backend::ServeLink;
use crate::driver::api::{Api, EventSource};

/// How long a test waits for something that must happen. Only a broken app
/// reaches it.
pub(super) const PATIENCE: Duration = Duration::from_secs(20);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Poll `cond` until it holds, or fail the test after [`PATIENCE`].
pub(super) fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !cond() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A door a test holds shut: whoever waits at it is blocked until `open`.
#[derive(Default)]
pub(super) struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
    arrived: AtomicUsize,
}

impl Gate {
    pub(super) fn new() -> Arc<Gate> {
        Arc::default()
    }

    pub(super) fn open(&self) {
        *lock(&self.open) = true;
        self.changed.notify_all();
    }

    /// Block until opened (bounded by [`PATIENCE`], so a bug fails a test).
    pub(super) fn pass(&self) {
        self.arrived.fetch_add(1, Ordering::SeqCst);
        let guard = lock(&self.open);
        let _ = self
            .changed
            .wait_timeout_while(guard, PATIENCE, |open| !*open)
            .unwrap_or_else(|p| p.into_inner());
    }

    /// How many have reached the gate.
    pub(super) fn arrivals(&self) -> usize {
        self.arrived.load(Ordering::SeqCst)
    }
}

/// What the scripted serve answers on `GET /approvals`, `/skills`, `/tools`.
#[derive(Clone, Copy)]
pub(super) struct Counts {
    pub approvals: usize,
    pub drafts: usize,
    pub untrusted_tools: usize,
}

/// The answers the serve was given: (approval id, verdict).
pub(super) type Decided = Arc<Mutex<Vec<(String, Decision)>>>;

/// The sessions it was asked to resume, in order.
pub(super) type Resumed = Arc<Mutex<Vec<String>>>;

/// The counts it answers with, how many times the skills were read, the
/// answers it was given and the sessions it was asked to resume.
struct Scripted(Counts, Arc<AtomicUsize>, Decided, Resumed);

fn refused() -> Error {
    Error::Io(io::Error::from(io::ErrorKind::ConnectionRefused))
}

struct Silent;

impl EventSource for Silent {
    fn next_item(&mut self) -> Result<Option<tole_client::StreamItem>, Error> {
        Ok(None)
    }
}

impl Api for Scripted {
    fn approvals(&self, _: Option<&str>) -> Result<ApprovalList, Error> {
        let rows: Vec<Value> = (0..self.0.approvals)
            .map(|i| {
                json!({
                    "id": format!("a{i}"), "sessionId": "s1", "tool": "write_file",
                    "description": "path: a.txt", "status": "pending",
                    "createdAtMs": 1_700_000_000_000u64, "expiresInSeconds": 900,
                    "summary": {"kind": "create_file", "target": "a.txt",
                                "effect": "adds", "insideWorkspace": true}
                })
            })
            .collect();
        Ok(serde_json::from_value(json!({ "approvals": rows })).expect("a list"))
    }

    fn skills(&self) -> Result<SkillsState, Error> {
        self.1.fetch_add(1, Ordering::SeqCst);
        let drafts: Vec<Value> = (0..self.0.drafts)
            .map(|i| {
                json!({
                    "id": format!("d{i}"), "name": format!("skill {i}"), "description": "How to",
                    "created_at": "2026-11-17", "hash": "sha256:cd", "tainted": false,
                    "warnings": [], "nearest": null
                })
            })
            .collect();
        Ok(serde_json::from_value(
            json!({"skills": [], "drafts": drafts, "archived": [], "notes": []}),
        )
        .expect("a skills answer"))
    }

    fn tools(&self) -> Result<ToolsState, Error> {
        let servers: Vec<Value> = (0..self.0.untrusted_tools)
            .map(|i| {
                json!({
                    "trust": "not_trusted", "name": format!("t{i}"), "state": "unapproved",
                    "tier": "user", "source": null, "version": null, "approved_at": null,
                    "secrets": [], "sandbox": "none", "manifest_hash": null, "lock": "-"
                })
            })
            .collect();
        Ok(
            serde_json::from_value(json!({"servers": servers, "notes": [], "probed": false}))
                .expect("a tools answer"),
        )
    }

    /// `p-old` resumes; `p-new` is refused as a session whose file is gone (404);
    /// any other is a session the serve made live.
    fn resume_session(&self, id: &str) -> Result<SessionOpened, Error> {
        lock(&self.3).push(id.to_owned());
        if id == "p-new" {
            return Err(Error::Status {
                status: 404,
                message: "unknown session".into(),
                body: Value::Null,
            });
        }
        Ok(
            serde_json::from_value(json!({"sessionId": id, "resumed": true, "alreadyLive": false}))
                .expect("an opened session"),
        )
    }

    /// Two past sessions in the workspace, `p-old` and `p-new`, one page.
    fn session_index(&self, _: &IndexQuery) -> Result<SessionIndex, Error> {
        let row = |id: &str, at: u64| {
            json!({"id": id, "name": null, "folder": "/w", "lastActivity": at, "entries": 3,
                   "turns": 1, "parent": null, "live": false, "busy": false})
        };
        Ok(serde_json::from_value(json!({
            "sessions": [row("p-new", 2_000), row("p-old", 1_000)],
            "nextCursor": null, "skipped": 0, "scanTruncated": false
        }))
        .expect("an index page"))
    }

    /// Every session it makes is `s1`, in the folder asked for.
    fn create_session(&self, req: &NewSession) -> Result<SessionOpened, Error> {
        let workspace = req.cwd.clone().unwrap_or_else(|| "/w".to_owned());
        Ok(
            serde_json::from_value(json!({"sessionId": "s1", "workspace": workspace}))
                .expect("an opened session"),
        )
    }

    fn decide_row(&self, row: &Approval, decision: Decision) -> Result<DecisionReply, Error> {
        lock(&self.2).push((row.id.clone(), decision));
        let status = match decision {
            Decision::Allow => "approved",
            Decision::Deny => "denied",
        };
        Ok(DecisionReply {
            id: row.id.clone(),
            status: status.to_owned(),
            resuming: None,
        })
    }
    fn cron_jobs(&self) -> Result<CronJobs, Error> {
        Err(refused())
    }
    fn cron_runs(&self, _: &str, _: usize) -> Result<CronRuns, Error> {
        Err(refused())
    }
    fn pause_cron_job(&self, _: &str) -> Result<CronJobState, Error> {
        Err(refused())
    }
    fn resume_cron_job(&self, _: &str) -> Result<CronJobState, Error> {
        Err(refused())
    }
    fn follow_events(&self, _: &str, _: u64) -> Box<dyn EventSource> {
        Box::new(Silent)
    }
    fn entries(&self, _: &str, _: u64, _: Option<usize>) -> Result<EntriesPage, Error> {
        Err(refused())
    }
    fn status(&self, _: &str) -> Result<SessionStatus, Error> {
        Err(refused())
    }
    fn prompt(&self, _: &str, _: &PromptRequest) -> Result<PromptReply, Error> {
        Err(refused())
    }
    fn cancel(&self, _: &str) -> Result<CancelReply, Error> {
        Err(refused())
    }
    fn interrupt(&self, _: &str, _: &InterruptRequest) -> Result<InterruptReply, Error> {
        Err(refused())
    }
    fn set_care(&self, _: &str, _: &CareRequest) -> Result<CareReply, Error> {
        Err(refused())
    }
    fn decide(&self, _: &str, _: Decision) -> Result<DecisionReply, Error> {
        Err(refused())
    }

    fn info(&self) -> Result<Info, Error> {
        Ok(serde_json::from_value(json!({
            "version": "1.0", "protocolVersion": 3, "features": ["profiles"], "scope": "full"
        }))
        .expect("an info answer"))
    }

    fn models(&self) -> Result<Models, Error> {
        Ok(
            serde_json::from_value(json!({"models": ["m1", "m2"], "default": "m1"}))
                .expect("a models answer"),
        )
    }

    fn profiles(&self) -> Result<Profiles, Error> {
        Ok(serde_json::from_value(json!({"profiles": [
            {"name": "reviewer", "persona": "Checks the result",
             "models": {"standard": "m2", "default": "standard"},
             "session_allow": ["read_file"]}
        ]}))
        .expect("a profiles answer"))
    }
}

/// A serve the test drives by hand.
pub(super) struct FakeServe {
    state: Mutex<ServeState>,
    epoch: AtomicU64,
    counts: Mutex<Option<Counts>>,
    pub retries: AtomicUsize,
    /// How many times `GET /skills` was asked.
    pub skills_calls: Arc<AtomicUsize>,
    pub restarts: AtomicUsize,
    pub closes: AtomicUsize,
    /// `retry` and `restart_serve` wait here, when set.
    pub command_gate: Mutex<Option<Arc<Gate>>>,
    /// `close_window` waits here, when set.
    pub close_gate: Mutex<Option<Arc<Gate>>>,
    pub dropped: Arc<AtomicBool>,
    /// The answers the serve was given.
    pub decided: Decided,
    /// The sessions the serve was asked to resume.
    pub resumed: Resumed,
    /// What `close_window` reports.
    pub close_outcome: Mutex<CloseOutcome>,
}

pub(super) fn running() -> ServeState {
    ServeState::Running {
        version: "1.0".into(),
    }
}

impl FakeServe {
    pub(super) fn new(state: ServeState, counts: Option<Counts>) -> Arc<FakeServe> {
        Arc::new(FakeServe {
            state: Mutex::new(state),
            epoch: AtomicU64::new(1),
            counts: Mutex::new(counts),
            retries: AtomicUsize::new(0),
            skills_calls: Arc::new(AtomicUsize::new(0)),
            restarts: AtomicUsize::new(0),
            closes: AtomicUsize::new(0),
            command_gate: Mutex::new(None),
            close_gate: Mutex::new(None),
            dropped: Arc::new(AtomicBool::new(false)),
            decided: Decided::default(),
            resumed: Resumed::default(),
            close_outcome: Mutex::new(CloseOutcome::Closed),
        })
    }

    /// The serve is now `state`; every change is a new epoch, as the real
    /// supervisor's observer makes it.
    pub(super) fn set(&self, state: ServeState) {
        *lock(&self.state) = state;
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    fn hold(gate: &Mutex<Option<Arc<Gate>>>) {
        let gate = lock(gate).clone();
        if let Some(gate) = gate {
            gate.pass();
        }
    }
}

impl Drop for FakeServe {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

impl ServeLink for FakeServe {
    fn state(&self) -> ServeState {
        lock(&self.state).clone()
    }

    fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    fn api(&self) -> Option<Arc<dyn Api>> {
        let counts = (*lock(&self.counts))?;
        Some(Arc::new(Scripted(
            counts,
            Arc::clone(&self.skills_calls),
            Arc::clone(&self.decided),
            Arc::clone(&self.resumed),
        )))
    }
}

impl Serve for FakeServe {
    fn retry(&self) {
        self.retries.fetch_add(1, Ordering::SeqCst);
        FakeServe::hold(&self.command_gate);
    }

    fn restart_serve(&self) {
        self.restarts.fetch_add(1, Ordering::SeqCst);
        FakeServe::hold(&self.command_gate);
    }

    fn close_window(self: Arc<Self>) -> CloseOutcome {
        self.closes.fetch_add(1, Ordering::SeqCst);
        FakeServe::hold(&self.close_gate);
        *lock(&self.close_outcome)
    }
}

/// A launcher that hands out `serve` after waiting at `gate`, if there is one.
pub(super) fn launcher_of(serve: Arc<FakeServe>, gate: Option<Arc<Gate>>) -> Launcher {
    Arc::new(move || {
        if let Some(gate) = &gate {
            gate.pass();
        }
        let serve: Arc<dyn Serve> = serve.clone();
        serve
    })
}
