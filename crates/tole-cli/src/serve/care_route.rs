//! `POST /sessions/{id}/care {"care": "<level>"}` (#1378): make an open session
//! stricter than its owner's config left it, never looser.
//!
//! The levels and their order are `tole_cli::approvals::care`. The route moves
//! the session up that order and nowhere else:
//!
//! - a level above the session's current one is recorded in its log (a
//!   `fact/care` register, a new entry, before anything changes in memory) and
//!   then takes effect for the very next tool call, through the handle the
//!   session's approver shares;
//! - the current level again is a `200` with `changed: false` and writes nothing;
//! - a lower level is a `409` that says so and changes nothing, and `look_only`
//!   is a `409` for a session that did not open in plan mode (its tools are
//!   fixed when it opens).
//!
//! Widening stays the owner's own file (`docs/faces.md`, "Change the allow
//! list"): there is no value of this body that adds a pattern or turns an
//! approval off. A read-only device token never reaches the route (`scope`).
//! The body is one small object with one known key; the value is never echoed.

use super::live_sessions::live;
use super::session_routes::with_idle_session;
use super::State;
use serde_json::{json, Value};
use tole_cli::approvals::care::{self, Care};

/// Bytes a body of this route may have: `{"care":"ask_first"}` is 21.
const MAX_BODY: usize = 256;

/// The level a body names, or the reason it is refused (400).
fn parse(body: &str) -> Result<Care, String> {
    let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(body) else {
        return Err("the body must be a JSON object".into());
    };
    let Some(word) = fields.get("care") else {
        return Err("missing care".into());
    };
    if fields.len() > 1 {
        return Err("the body holds fields this route does not know".into());
    }
    let word = word.as_str().ok_or("care must be a string")?;
    Care::parse(word).ok_or_else(|| {
        let known: Vec<&str> = Care::ALL.iter().map(|c| c.as_str()).collect();
        format!("unknown care level; use one of: {}", known.join(", "))
    })
}

pub(super) fn route(state: &State, id: &str, body: &str) -> (u16, Value) {
    if body.len() > MAX_BODY {
        return (
            413,
            json!({"error": "the body is too large for this route"}),
        );
    }
    let want = match parse(body) {
        Ok(c) => c,
        Err(e) => return (400, json!({"error": e})),
    };
    let handle = match live(state, id) {
        Ok(st) => st.care,
        Err(unknown) => return unknown,
    };
    let mut changed = false;
    let done = with_idle_session(state, id, |storage| {
        let now = handle.get();
        if want < now {
            return Err((
                409,
                format!(
                    "care only tightens: this task is at {}, and {} is looser; allowing more \
                     is the owner's config, not a request",
                    now.as_str(),
                    want.as_str()
                ),
            ));
        }
        if want == now {
            return Ok(());
        }
        if want == Care::LookOnly {
            return Err((
                409,
                "look_only is chosen when a task starts: this task's tools are fixed".into(),
            ));
        }
        // The log first: a log that cannot take the entry leaves the level as it was.
        tole_core::storage::Storage::commit(
            storage,
            tole_core::storage::Commit::new().register(care::record_write(want)),
        )
        .map_err(|e| (500, format!("recording the care: {e}")))?;
        changed = handle.narrow(want).map_err(|_| {
            (
                500,
                "the care moved while it was being recorded".to_string(),
            )
        })?;
        Ok(())
    });
    let level = handle.get().as_str();
    match done {
        Ok(()) => {
            if changed {
                eprintln!("tole: session/{id} care is now {level} (serve)");
            }
            (200, json!({"id": id, "care": level, "changed": changed}))
        }
        Err((status, mut error)) => {
            error["care"] = json!(level);
            (status, error)
        }
    }
}
