//! `POST /approvals/{id}/decision`: a person's decision (#200), moved out of `serve.rs`
//! (#1251 size ratchet), and the resume an allow starts.

use super::approval_audit::write_approval_audit;
use super::{announce_turn, pct, State};
use serde_json::json;
use std::sync::Arc;
use tole_cli::approvals::ApprovalQueue;
use tole_cli::session_host::{lock_sessions, SharedSessions};
use tole_cli::webhook_out::turn::TurnNotifier;

pub(super) fn route(state: &State, p: &str, body: &str) -> (u16, serde_json::Value) {
    let id = match pct::id(
        p.trim_start_matches("/approvals/")
            .trim_end_matches("/decision"),
    ) {
        Ok(id) => id.into_owned(),
        Err(refused) => return refused,
    };
    // A delegated child's request (#714): the durable queue, not
    // serve's in-memory one. The child is already waiting: no resume.
    if id.starts_with("dap-") {
        let sx = tole_cli::serve_delegation::egress();
        return tole_cli::serve_delegation::decide_route(
            tole_core::paths::tole_data_dir().as_deref(),
            &sx,
            tole_cli::delegated_approver::real_now(),
            &tole_cli::config_apply::real_env,
            &id,
            body,
        );
    }
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return (400, json!({"error": "invalid JSON body"}));
    };
    let allow = match req.get("decision").and_then(|v| v.as_str()) {
        Some("allow") => true,
        Some("deny") => false,
        _ => return (400, json!({"error": "decision must be 'allow' or 'deny'"})),
    };
    let (session_id, tool, status) = match state.approvals.decide(&id, allow) {
        tole_cli::approvals::DecisionOutcome::Decided {
            status,
            session_id,
            tool,
            transitioned,
            ..
        } => {
            let same = match status {
                tole_cli::approvals::ApprovalStatus::Approved => allow,
                tole_cli::approvals::ApprovalStatus::Denied => !allow,
                _ => false,
            };
            // Not the first decision (a repeat, a flip after the fact,
            // or an entry that had already expired): nothing is audited
            // and nothing resumes, so the durable trail keeps the
            // verdict that took effect and the one-shot is not replayed
            // twice. The same verdict again is idempotent, a different
            // one is a conflict. The one exception is a first decision
            // whose audit write failed: its retry finishes the job.
            let owes_audit = !transitioned
                && same
                && state
                    .audit_pending
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .contains(&id);
            if !transitioned && !owes_audit {
                return if same {
                    (
                        200,
                        json!({"id": id, "status": status.as_str(), "resuming": false}),
                    )
                } else {
                    (
                        409,
                        json!({
                            "error": format!("approval already {}", status.as_str()),
                            "id": id,
                            "status": status.as_str(),
                        }),
                    )
                };
            }
            (session_id, tool, status)
        }
        // Not before auto mode is installed (#995).
        tole_cli::approvals::DecisionOutcome::Deciding => {
            return (
                409,
                json!({"error": "being decided automatically; list the approvals for the result",
                       "id": id, "status": "pending"}),
            );
        }
        tole_cli::approvals::DecisionOutcome::Unknown => {
            return (404, json!({"error": "unknown approval id"}));
        }
    };
    // Durable audit — REQUIRED (cora MAJOR): the decision lands
    // on the session even when the in-memory handle was evicted
    // (reopen from disk) and even when a turn holds the storage
    // lock (block: the audit contract outweighs latency here).
    // A total failure is a 5xx, never a silent skip.
    let audit = write_approval_audit(state, &session_id, &id, allow, &tool);
    {
        let mut pending = state
            .audit_pending
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if audit.is_err() {
            pending.insert(id.clone());
        } else {
            pending.remove(&id);
        }
    }
    if audit.is_err() {
        return (
            500,
            json!({"error": "audit write failed — decision NOT recorded;                            the queue entry reflects the verdict but the durable                            trail is incomplete"}),
        );
    }
    if allow {
        // Approvals-only resume: the replayed guarded effect
        // consults the approver, the one-shot matches, the tool
        // executes. Runs off-thread — the turn may take a while.
        // Bounded without the connection cap: an approval id is decided
        // once (a repeat returns above, without a resume) and pending
        // approvals only come
        // from the capped, one-turn-per-session map.
        let sessions = Arc::clone(&state.sessions);
        let sid = session_id.clone();
        // A session this server does not host is a parked cron run
        // (#581): it resumes through the cron ledger instead.
        let serve_session = lock_sessions(&state.sessions).get(&sid).is_some();
        // Neither live here nor parked in the cron ledger: nothing
        // can run the approved call (the session was evicted or its
        // process restarted). Say so instead of promising a resume.
        // An error reading the ledger is not a "no": the resume below
        // surfaces it in the log, as before.
        if !serve_session && matches!(tole_cli::cron::has_parked_run(&sid), Ok(false)) {
            // The grant must not outlive the refusal: a session
            // reopened later would consume it silently.
            state.approvals.revoke_one_shot(&id);
            return (
                409,
                json!({
                    "error": "the decision is recorded, but the session is not live in \
                              this server and no cron run is parked on it, so nothing \
                              was resumed; reopen it with POST /sessions {\"resume\": \
                              \"<id>\"} and send a new prompt",
                    "id": id,
                    "status": status.as_str(),
                    "resuming": false,
                }),
            );
        }
        let queue = Arc::clone(&state.approvals);
        let turn_notifier = state.turn_events.get().cloned();
        std::thread::spawn(move || {
            if serve_session {
                return resume_live(sessions, &queue, turn_notifier.as_ref(), &sid);
            }
            match tole_cli::cron::resume_after_approval(queue, &sid) {
                Ok(Some((fire, status))) => {
                    eprintln!("tole serve: cron run {fire} resumed: {status:?}")
                }
                Ok(None) => eprintln!("tole serve: no parked cron run for session {sid}"),
                Err(e) => eprintln!("tole serve: cron resume failed: {e}"),
            }
        });
        (
            202,
            json!({"id": id, "status": status.as_str(), "resuming": true}),
        )
    } else {
        (200, json!({"id": id, "status": status.as_str()}))
    }
}

/// Run the turn an allow resumes in a live session, on the caller's thread.
fn resume_live(
    sessions: SharedSessions,
    queue: &Arc<ApprovalQueue>,
    turns: Option<&TurnNotifier>,
    sid: &str,
) {
    let turn = tole_cli::session_host::resume_session_turn_with_end(
        Arc::clone(&sessions),
        sid,
        Some(queue),
    );
    if let Err(e) = &turn {
        eprintln!("tole serve: approval resume failed: {}", e.message);
    }
    announce_turn(turns, queue, sid, &turn);
    let st = lock_sessions(&sessions).get(sid).cloned();
    if let Some(st) = st {
        st.warm_status();
    }
}
