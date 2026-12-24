//! The decision audit of a remote approval: one register on the session's durable log.

use super::State;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};
use tole_cli::approvals::ApprovalQueue;
use tole_cli::session_host::lock_sessions;
use tole_core::register::RegisterWrite;
use tole_core::storage::{Commit, JsonlStorage, Storage};

/// How long a late deny waits for a log that a turn may hold for minutes.
const LATE_WAIT: Duration = Duration::from_millis(250);

/// What a person decided and the log does not say yet.
#[derive(Default)]
pub(super) struct Unwritten {
    /// The approvals whose first decision could not be recorded: a retry owes it.
    pub audits: BTreeSet<String>,
    /// By session, the late denies that wait for the running turn, by approval id. A
    /// session that is here has one thread waiting for its log.
    late: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Recorded {
    Now,
    /// A turn holds the log: a thread writes it when the turn ends. Serve does not end
    /// cleanly before that, and a session of a serve that ended otherwise reopens
    /// without automatic review.
    Later,
}

/// Write the decision audit register onto the session's durable log:
/// via the in-memory handle when present (blocking lock), reopening the
/// JSONL from disk when the session was evicted. Errors propagate.
pub(super) fn write_approval_audit(
    state: &State,
    session_id: &str,
    approval_id: &str,
    allow: bool,
    tool: &str,
    deny_marks: &[String],
) -> Result<(), String> {
    let mut value = json!({
        "decision": if allow { "allow" } else { "deny" },
        "tool": tool,
        "approvalId": approval_id,
        "decidedAtMs": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
    });
    // Next to automatic verdicts (#995) a person's says so; without auto mode
    // the entry is what it always was.
    if state.approvals.auto_mode().is_some() {
        value["source"] = json!("human");
    }
    let register = RegisterWrite::set("fact", format!("approval_{approval_id}"), value);
    // One commit with the decision: what a person refused, for the automatic
    // reviewer after a restart. Empty without auto mode.
    let mut commit = Commit::new().register(register);
    for mark in tole_cli::approvals::auto::denial_writes(deny_marks, approval_id) {
        commit = commit.register(mark);
    }
    commit_to(state, session_id, commit)?;
    note_recorded(&state.approvals, session_id, deny_marks);
    Ok(())
}

/// Record what a person's deny refused although the approval itself was already
/// decided another way: the marks alone, the decision's register stays. Does not wait
/// for a turn: the refusal holds in this process already.
pub(super) fn write_late_refusal(
    state: &State,
    session_id: &str,
    approval_id: &str,
    deny_marks: &[String],
) -> Result<Recorded, String> {
    let marks = BTreeMap::from([(approval_id.to_string(), deny_marks.to_vec())]);
    let Some(storage) = live_log(state, session_id) else {
        commit_to(state, session_id, late_commit(&marks))?;
        note_recorded(&state.approvals, session_id, deny_marks);
        return Ok(Recorded::Now);
    };
    let waiting = unwritten(&state.audit_pending)
        .late
        .contains_key(session_id);
    if !waiting {
        if let Some(mut log) = lock_within(&storage, LATE_WAIT) {
            let done = log.commit(late_commit(&marks));
            done.map_err(|e| e.to_string())?;
            note_recorded(&state.approvals, session_id, deny_marks);
            return Ok(Recorded::Now);
        }
    }
    let mut all = unwritten(&state.audit_pending);
    if let Some(waits) = all.late.get_mut(session_id) {
        waits.extend(marks);
        return Ok(Recorded::Later);
    }
    let (owed, queue) = (
        Arc::clone(&state.audit_pending),
        Arc::clone(&state.approvals),
    );
    let id = session_id.to_string();
    let writer = move || {
        let mut log = storage.lock().unwrap_or_else(PoisonError::into_inner);
        // Taken with the log in hand: a deny from here on has a writer of its own.
        let marks = unwritten(&owed).late.remove(&id).unwrap_or_default();
        match log.commit(late_commit(&marks)) {
            Ok(_) => marks.values().for_each(|m| note_recorded(&queue, &id, m)),
            Err(e) => eprintln!("tole serve: late deny in session {id} not recorded: {e}"),
        }
    };
    let thread = std::thread::Builder::new().name("late-deny".into());
    let thread = thread.spawn(writer).map_err(|e| e.to_string())?;
    all.late.insert(session_id.to_string(), marks);
    drop(all);
    state.ready.helpers.add(false, thread);
    Ok(Recorded::Later)
}

fn late_commit(marks: &BTreeMap<String, Vec<String>>) -> Commit {
    let writes = |(id, m): (&String, &Vec<String>)| {
        tole_cli::approvals::auto::denial_writes(m, id).collect::<Vec<_>>()
    };
    let writes = marks.iter().flat_map(writes);
    writes.fold(Commit::new(), |c, w| c.register(w))
}

fn note_recorded(queue: &ApprovalQueue, session_id: &str, marks: &[String]) {
    if let Some(mode) = queue.auto_mode() {
        mode.recorded(session_id, marks);
    }
}

fn unwritten(all: &Mutex<Unwritten>) -> MutexGuard<'_, Unwritten> {
    all.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The lock of `m`, when it is free within `wait`.
pub(super) fn lock_within<T>(m: &Mutex<T>, wait: Duration) -> Option<MutexGuard<'_, T>> {
    let start = Instant::now();
    loop {
        match m.try_lock() {
            Ok(g) => return Some(g),
            Err(TryLockError::Poisoned(p)) => return Some(p.into_inner()),
            Err(TryLockError::WouldBlock) if start.elapsed() >= wait => return None,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// The log of a live session. The map lock is released before the log's own is taken: a
/// turn holds that one for its whole duration, and a frozen map would stall every route
/// (cora MAJOR).
fn live_log(state: &State, session_id: &str) -> Option<Arc<Mutex<JsonlStorage>>> {
    let sessions = lock_sessions(&state.sessions);
    sessions.get(session_id).map(|st| Arc::clone(&st.storage))
}

fn commit_to(state: &State, session_id: &str, commit: Commit) -> Result<(), String> {
    if let Some(storage) = live_log(state, session_id) {
        let mut storage = storage.lock().unwrap_or_else(|p| p.into_inner());
        return storage
            .commit(commit)
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    // Evicted: reopen the queue-time durable path — the EXACT file the
    // session was created with (cwd-dependent layouts defeat daemon-cwd
    // guesses, cora MAJOR).
    let path = state
        .approvals
        .storage_path(session_id)
        .ok_or_else(|| format!("no queued approval for session {session_id}"))?;
    let mut storage = JsonlStorage::open(path).map_err(|e| e.to_string())?;
    storage
        .commit(commit)
        .map(|_| ())
        .map_err(|e| e.to_string())
}
