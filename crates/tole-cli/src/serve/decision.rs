//! `POST /approvals/{id}/decision`: a person's decision (#200), moved out of `serve.rs`
//! (#1251 size ratchet), and the resume an allow starts, which the automatic reviewer
//! (#995, `auto`) shares.

use super::approval_audit::{write_approval_audit, write_late_refusal, Recorded};
use super::{announce_turn, pct, State};
use serde_json::json;
use std::sync::Arc;
use tole_cli::approvals::{auto::DecidedBy, ApprovalQueue};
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
    let (session_id, tool, status, marks) = match state.approvals.decide(&id, allow) {
        tole_cli::approvals::DecisionOutcome::Decided {
            status,
            session_id,
            tool,
            transitioned,
            decided_by,
            deny_marks,
            ..
        } => {
            // The automatic reviewer was first (#995, A7): always a conflict, so
            // nobody believes that their decision took effect.
            let by_auto = decided_by == Some(DecidedBy::Auto);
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
                    .audits
                    .contains(&id);
            if !transitioned && !owes_audit {
                // A deny that came after the reviewer, the expiry or the person's own
                // allow changes nothing about this approval, but the call and its file
                // are refused from now on. Asked again, a failed record is written again.
                let repeat = decided_by == Some(DecidedBy::Human)
                    && status == tole_cli::approvals::ApprovalStatus::Denied;
                let mut later = false;
                if !repeat && !deny_marks.is_empty() {
                    match write_late_refusal(state, &session_id, &id, &deny_marks) {
                        Ok(recorded) => later = recorded == Recorded::Later,
                        Err(e) => {
                            eprintln!("tole serve: late deny of approval {id} not recorded: {e}");
                            return (
                                500,
                                json!({"error": "the approval was already decided, and the \
                                                 refusal of further calls could not be recorded; \
                                                 it holds until the server restarts, send it again",
                                       "id": id, "status": status.as_str()}),
                            );
                        }
                    }
                }
                return if same && !by_auto {
                    (
                        200,
                        json!({"id": id, "status": status.as_str(), "resuming": false}),
                    )
                } else {
                    let mut answer = json!({
                        "error": format!("approval already {}", status.as_str()),
                        "id": id,
                        "status": status.as_str(),
                    });
                    if let Some(by) = decided_by {
                        answer["decidedBy"] = json!(by.as_str());
                    }
                    if by_auto {
                        answer["error"] = json!(format!(
                            "approval already {} automatically",
                            status.as_str()
                        ));
                    }
                    if later {
                        // Never waits for the turn that holds the log.
                        answer["refusalRecorded"] = json!(false);
                        answer["error"] = json!(format!(
                            "{}; further calls are refused from now on, and that is recorded \
                             when the running turn ends",
                            answer["error"].as_str().unwrap_or_default()
                        ));
                    }
                    (409, answer)
                };
            }
            (session_id, tool, status, deny_marks)
        }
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
    let audit = write_approval_audit(state, &session_id, &id, allow, &tool, &marks);
    {
        let mut pending = state
            .audit_pending
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if audit.is_err() {
            pending.audits.insert(id.clone());
        } else {
            pending.audits.remove(&id);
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
pub(super) fn resume_live(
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
