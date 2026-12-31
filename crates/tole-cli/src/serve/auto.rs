//! Approval auto mode (#995) on the serve face: start-up, the per-session opt-in, the
//! request's opt-out, the kill switch, and what the reviewer's worker needs from the live
//! sessions. The rules are `tole_cli::approvals::auto`; the design is
//! `docs/approval-auto-mode.md`.

use super::approval_audit::lock_within;
use super::decision::resume_live;
use super::State;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::Duration;
use tole_cli::approvals::auto::judge::{self, Factory};
use tole_cli::approvals::auto::worker::{self, AutoHost, LogError};
use tole_cli::approvals::auto::{off_write, sealed, AutoMode, AutoPolicy, JudgeJob, SessionAuto};
use tole_cli::approvals::care::CareHandle;
use tole_cli::config::Config;
use tole_cli::serve_support::profiles::SessionProfile;
use tole_cli::session_host::{lock_sessions, SessionState};
use tole_cli::webhook_out::Event;
use tole_core::storage::{Commit, Storage};

type Refused = (u16, Value);

/// How often the timer looks for due entries.
const TICK: Duration = Duration::from_secs(2);

/// Install auto mode and start its timer; `None`, and nothing at all, when the
/// USER config `cfg` does not turn it on. Turned on without effect, it says why.
pub(super) fn start(
    state: &Arc<State>,
    cfg: &Config,
    destinations: &tole_cli::webhook_out::Destinations,
    stop: &Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    // No profile source, no policy: a second layer, serve refuses `--no-config` (#855).
    state.profiles.config.as_ref()?;
    let table = cfg.approvals.as_ref().and_then(|a| a.auto.as_ref());
    if table.is_some_and(|a| a.enabled == Some(true)) {
        for line in tole_cli::config::auto_approval_lines(cfg) {
            eprintln!("tole serve: {line}");
        }
    }
    let policy = AutoPolicy::from_config(cfg)?;
    if tole_cli::config::auto_refusal(cfg).is_some() {
        return None;
    }
    let told = destinations.names().any(|n| {
        let d = destinations.get(n);
        d.is_some_and(|d| d.events.contains(&Event::ApprovalResolved))
    });
    if !told && !policy.classes.is_empty() {
        eprintln!(
            "tole serve: warning: no webhook destination lists approval_resolved, so an \
             automatic decision is only in this log, the approval list and the session log"
        );
    }
    state.approvals.install_auto(AutoMode::new(policy));
    let host = Arc::new(Host(Arc::downgrade(state)));
    let queue = Arc::clone(&state.approvals);
    Some(worker::spawn(queue, host, Arc::clone(stop), TICK))
}

/// `"approval_auto"` of `POST /sessions`: a request may only turn it off. Not
/// looked at without auto mode, as any unknown field.
pub(super) fn request_turns_off(state: &State, req: &Value) -> Result<bool, Refused> {
    if state.approvals.auto_mode().is_none() {
        return Ok(false);
    }
    match req.get("approval_auto") {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(false)) => Ok(true),
        Some(_) => Err((
            400,
            json!({"error": "approval_auto can only be false: the user config turns automatic \
                    review on, never a request"}),
        )),
    }
}

/// Auto mode for a session that is being opened: only when it is installed and
/// the session's profile opts in.
pub(super) fn for_session(
    state: &State,
    profile: Option<&SessionProfile>,
    cwd: &str,
    storage_dir: &Path,
    care: &CareHandle,
) -> Option<SessionAuto> {
    let mode = state.approvals.auto_mode()?;
    let opted = profile?.auto.as_ref()?;
    let own = [storage_dir.to_path_buf()];
    SessionAuto::new(
        Arc::clone(mode),
        Path::new(cwd),
        &own,
        care.clone(),
        opted.advisor.clone(),
    )
}

/// Before the session goes live: take over what a person refused and record the request's
/// opt-out. A session that is reopened has auto mode only when its log is sealed, so not
/// when the open itself wrote something (the notice of an MCP server that did not start). `id` is the one the queue knows
/// the session by; the header of a renamed log says another.
pub(super) fn settle_log(
    state: &State,
    auto: Option<&SessionAuto>,
    (id, session): (&str, &SessionState),
    loading: bool,
    turn_off: bool,
) -> Result<(), Refused> {
    let Some(mode) = state.approvals.auto_mode() else {
        return Ok(());
    };
    let mut log = session.storage.lock().unwrap_or_else(|e| e.into_inner());
    let proven = !loading || sealed(id, &*log);
    if turn_off {
        log.commit(Commit::new().register(off_write()))
            .map_err(|e| {
                (
                    500,
                    json!({"error": format!("recording approval_auto: {e}")}),
                )
            })?;
    }
    mode.recall(id, &*log);
    let on = proven && !turn_off;
    mode.track(id, &session.path, on && auto.is_some());
    if let (Some(auto), false) = (auto, on) {
        auto.turn_off();
    }
    Ok(())
}

/// The clean end of serve, after the last connection, turn and helper thread: seal the
/// log of every live session that owes nothing. Anything else ends without a seal.
pub(super) fn seal_all(state: &State) {
    let Some(mode) = state.approvals.auto_mode() else {
        return;
    };
    for (id, session) in lock_sessions(&state.sessions).iter() {
        let Some(mut log) = lock_within(&session.storage, Duration::ZERO) else {
            continue;
        };
        if let Err(e) = mode.seal(id, &mut *log) {
            eprintln!("tole serve: session {id} has no automatic review when reopened: {e}");
        }
    }
}

/// `POST /approvals/auto {"enabled": false}`: the kill switch (A17). A route only
/// while auto mode is installed.
pub(super) fn switch_route(state: &State, body: &str) -> (u16, Value) {
    if state.approvals.auto_mode().is_none() {
        return (404, json!({"error": "not found"}));
    }
    let Ok(Value::Object(req)) = serde_json::from_str::<Value>(body) else {
        return (400, json!({"error": "the body must be a JSON object"}));
    };
    if req.len() != 1 || req.get("enabled") != Some(&Value::Bool(false)) {
        return (
            400,
            json!({"error": "the only body is {\"enabled\": false}: automatic review is turned on \
                    in the user config, and a restart brings it back"}),
        );
    }
    state.approvals.switch_auto_off();
    eprintln!("tole serve: automatic approval review switched off until a restart");
    (200, json!({"enabled": false}))
}

/// The worker's view of the live sessions. Weak: a helper thread does not keep
/// the server's state.
pub(super) struct Host(pub(super) Weak<State>);

impl Host {
    fn live(&self, id: &str) -> Option<(Arc<State>, SessionState)> {
        let state = self.0.upgrade()?;
        let found = lock_sessions(&state.sessions).get(id).cloned();
        found.map(|s| (state, s))
    }
}

impl AutoHost for Host {
    fn with_log(
        &self,
        job: &JudgeJob,
        write: &mut dyn FnMut(&mut dyn Storage) -> Result<(), String>,
    ) -> Result<(), LogError> {
        // Only a live session: a verdict on one that is gone could not resume it.
        let (_, session) = self.live(&job.session_id).ok_or(LogError::Gone)?;
        let mut log = session.storage.lock().unwrap_or_else(|e| e.into_inner());
        write(&mut *log).map_err(LogError::Failed)
    }

    fn judge(&self, job: &JudgeJob, timeout: Duration) -> Result<(Factory, String), String> {
        let (state, session) = self
            .live(&job.session_id)
            .ok_or("the session is not live")?;
        let mode = state.approvals.auto_mode().ok_or("auto mode is off")?;
        let cfg = tole_cli::turn_runner::provider_config()?;
        let named = mode.policy.model.clone();
        let model = match named.or_else(|| job.candidate.advisor.clone()) {
            Some(m) => m,
            // A profile that lost its models since the start: not the project's choice.
            None if session.model.is_none() && tole_cli::config::project_model() => {
                return Err("the session's model comes from the project config".into());
            }
            None => {
                let default = session.model.as_deref().unwrap_or(&cfg.model);
                let log = session.storage.lock().unwrap_or_else(|e| e.into_inner());
                tole_cli::turn_runner::session_model(&*log, default)
            }
        };
        if model.trim().is_empty() {
            return Err("no model".into());
        }
        Ok((judge::factory(cfg, model.clone(), timeout), model))
    }

    fn resume(&self, job: &JudgeJob) {
        let Some((state, _)) = self.live(&job.session_id) else {
            return;
        };
        resume_live(
            Arc::clone(&state.sessions),
            &state.approvals,
            state.turn_events.get(),
            &job.session_id,
        );
    }
}

#[cfg(test)]
#[path = "../../tests/unit/serve_auto_tests.rs"]
mod tests;
