//! The prompt turn of a server session: one user message, run to its end.
use super::*;
use crate::session::request_id::replay;
use crate::turn_runner::TurnRunError;
use tole_core::storage::JsonlStorage;
use tole_core::turn::UserTurn;

/// [`run_session_turn_detailed`] with the typed end of a failed turn (#962),
/// for the one face that announces turn ends (`tole serve`), and the client's
/// request id (#1355): the id is recorded on the user message, and a prompt
/// whose id the session's log already holds runs no turn. It gets the stored
/// answer (`TurnResult::replayed`), or a conflict `TurnError` (same id with
/// another prompt, a turn still running or ended without an answer).
pub fn run_session_turn_with_end(
    sessions: SharedSessions,
    session_id: &str,
    prompt: &str,
    images: &[tole_core::image::ImageRef],
    observer: Option<StdArc<dyn tole_core::turn::TurnObserver>>,
    approvals: Option<&crate::approvals::ApprovalQueue>,
    request_id: Option<&str>,
) -> Result<TurnResult, TurnError> {
    // Brief map lock: claim the session for this turn. The MAP lock is
    // released here — a running turn holds only its OWN storage lock, so
    // the transport loop stays live (CodeCora deadlock finding).
    let claimed = lock_sessions(&sessions).claim_turn(session_id);
    let (state, _busy_guard) = match claimed {
        Ok(claim) => claim,
        // Busy: a repeat of an id the log already holds is answered from the
        // FILE (a turn holds the storage lock), not refused as a second prompt.
        Err(busy) => {
            return match busy_repeat(&sessions, session_id, prompt, request_id) {
                Some(done) => repeat_result(done, None),
                None => Err(TurnError::before_turn(busy)),
            }
        }
    };
    let queue_mark = approvals.map(|q| q.mark());
    let settle = state
        .settles
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        + 1;
    let refresher = state.clone();
    let SessionState {
        storage,
        registry,
        memory,
        system_prompt,
        first_prompt_done,
        cancel,
        model,
        profile,
        ..
    } = state;

    // Memory loop, pre-turn (first prompt of a fresh session only). An
    // image-only prompt (#559) has no text to recall on.
    let effective = if *first_prompt_done.lock().expect("fpd lock") || prompt.trim().is_empty() {
        prompt.to_string()
    } else {
        crate::turn_runner::with_recalled_memory(memory.as_ref(), prompt)
    };

    // Lock the storage for the rest of the turn. The provider is built
    // fresh every turn (issue #176): a `fact/model` register override —
    // set durably by `tole acp`'s session/set_config_option — wins over
    // the env default. serve sessions have no setter today, so this is
    // a no-op there.
    let mut storage = storage.lock().unwrap_or_else(|p| p.into_inner());
    // Under the claim and the lock, so no other turn can record the id between
    // this look and the commit of the user message below.
    if let Some(done) = request_id.and_then(|id| replay(storage.entries(), id, prompt, false)) {
        return repeat_result(done, queue_mark);
    }
    crate::session::interrupted::refuse(&*storage).map_err(TurnError::before_turn)?;
    // Model routing (#586, #945): once, at the first prompt of a NEW session.
    if !*first_prompt_done.lock().expect("fpd lock") && model.is_none() {
        route_first_prompt(&mut *storage, profile.as_deref(), prompt, &registry)
            .map_err(|e| TurnError::failed(e, TurnCode::Internal, &*storage, settle))?;
    }
    // Live-token sinks (issue #196 phase 3): when an observer is wired
    // (ACP, serve with an open event stream), streamed reasoning/content
    // deltas flow to it DURING the provider call; the decisive output
    // semantics are unchanged. The same configuration applies to a reserve
    // provider (#209). The turn itself is the shared runner (#525).
    let plan = crate::turn_runner::TurnPlan {
        cfg: session_provider_config(model.as_deref())
            .map_err(|e| TurnError::failed(e, TurnCode::Provider, &*storage, settle))?,
        registry: &registry,
        system_prompt: system_prompt.as_deref(),
        cancel: &cancel,
        observer: observer.as_ref(),
        resolve_parked: false,
        compaction: None,
    };
    // The plan settles no parked turn and compacts nothing (set just above),
    // so this is the runner's turn with the request id on the user message.
    let mut provider = plan
        .provider(&*storage)
        .map_err(|e| run_error(e, &*storage, settle))?;
    let input = UserTurn {
        text: &effective,
        images,
        request_id,
    };
    let outcome = tole_core::turn::run_user_turn(
        &mut *storage,
        &mut *provider,
        &registry,
        &input,
        &cancel,
        observer.as_ref().map(|o| o.as_ref()),
    )
    .map_err(|e| run_error(TurnRunError::Storage(e), &*storage, settle))?;

    #[cfg(feature = "shell-tools")]
    if let tole_core::turn::TurnOutcome::Final { text, wrote } = &outcome {
        crate::turn_runner::remember(memory.as_ref(), session_id, prompt, text, *wrote);
    }
    *first_prompt_done.lock().expect("fpd lock") = true;
    // The turn is over: the footer's last-known values are these (#573).
    refresher.refresh_status(&*storage);

    finish(&outcome, &*storage, settle, queue_mark)
}

/// What `replay` found for a repeated request id: the stored answer (no turn
/// end to announce, nothing ran) or the conflict.
fn repeat_result(
    done: Result<(String, String), String>,
    queue_mark: Option<u64>,
) -> Result<TurnResult, TurnError> {
    done.map_err(TurnError::before_turn)
        .map(|(text, entry)| TurnResult {
            stop: "end_turn".into(),
            text: Some(text),
            approval_tool: None,
            queue_mark,
            turn_end: None,
            problem: None,
            replayed: Some(entry),
        })
}

/// [`replay`] on a session that is running a turn: the log is read from its
/// file, since the turn holds the storage lock. An id the log does not hold
/// stays the plain "busy" refusal.
fn busy_repeat(
    sessions: &SharedSessions,
    session_id: &str,
    prompt: &str,
    request_id: Option<&str>,
) -> Option<Result<(String, String), String>> {
    let request_id = request_id?;
    let path = lock_sessions(sessions).get(session_id)?.path.clone();
    let log = JsonlStorage::open_read_only(&path).ok()?;
    replay(log.entries(), request_id, prompt, true)
}
