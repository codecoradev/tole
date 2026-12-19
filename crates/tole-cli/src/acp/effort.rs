//! The ACP reasoning-effort selector (#1479): the per-session knob over the
//! process-wide effort (flag > env > config, unchanged). It writes the same
//! durable `fact/reasoning_effort` register as the TUI `/thinking`, which
//! `session_effort` already honors when every face builds its provider — so
//! the selector changes what the NEXT turn sends and survives
//! `session/load` in a fresh process.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::config_options::{config_options_for, SessionApprovalState};
use super::wire::{reply, reply_error, Conn};
use tole_cli::session_host::lock_sessions;

/// The selector's advertised values: `unset` ("send nothing" — the provider
/// default) plus the provider's own levels, lowest first. `unset` is first so
/// a cleared override is always selectable; the four levels are indexed from
/// the provider's own list so the two can never drift.
pub(crate) const EFFORT_OPTIONS: [&str; 5] = [
    "unset",
    tole_core::openai::REASONING_EFFORTS[0],
    tole_core::openai::REASONING_EFFORTS[1],
    tole_core::openai::REASONING_EFFORTS[2],
    tole_core::openai::REASONING_EFFORTS[3],
];

/// Build the `configOptions` entry for the reasoning-effort selector, always
/// advertised: there is always a current value (`unset` included) and no
/// external list gates it, unlike the model picker. Category `thought_level`
/// per the ACP spec's `SessionConfigOptionCategory`; `currentValue` is always
/// one of the options.
pub(crate) fn effort_config_option(current: &str) -> Value {
    let label = |v: &str| {
        let mut c = v.chars();
        match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            None => String::new(),
        }
    };
    json!({
        "id": "effort",
        "name": "Reasoning effort",
        "category": "thought_level",
        "type": "select",
        "currentValue": current,
        "options": EFFORT_OPTIONS
            .iter()
            .map(|v| {
                let mut o = json!({"value": v, "name": label(v)});
                if *v == "unset" {
                    o["description"] = json!("Provider default (nothing sent)");
                }
                o
            })
            .collect::<Vec<_>>(),
    })
}

/// The session's CURRENT effort as the selector renders it: the durable
/// register override, else the process default (flag > env > config, the
/// accessor `config_apply::install_effort` writes), else `unset`. Mirrors
/// `session_model_override` for the picker's `currentValue ∈ options`
/// invariant; the reply must show the CURRENT selection.
pub(super) fn session_effort_current(
    storage: &Arc<Mutex<tole_core::storage::JsonlStorage>>,
) -> String {
    let storage = storage.lock().unwrap_or_else(|p| p.into_inner());
    tole_cli::turn_runner::session_effort(
        &*storage,
        tole_cli::config_apply::default_effort().as_deref(),
    )
    .unwrap_or_else(|| "unset".to_string())
}

/// The `effort` config option (`session/set_config_option`, `configId:
/// "effort"`): persist the choice (`unset` clears the override) as a durable
/// register write — the same mechanism as the model picker — and reply with
/// the complete config state. Like `model`, it needs the session's storage
/// mutex, so a running turn refuses it and it applies to the NEXT turn.
pub(super) fn set_effort_option(
    conn: &Conn,
    id: Option<Value>,
    sessions: &tole_cli::session_host::SharedSessions,
    approval_states: &Arc<Mutex<HashMap<String, SessionApprovalState>>>,
    session_id: &str,
    value: &str,
    models: &[String],
) {
    if !EFFORT_OPTIONS.contains(&value) {
        reply_error(
            conn,
            id,
            &format!("session/set_config_option: unknown effort value: {value}"),
        );
        return;
    }
    // Busy-check BEFORE touching the storage mutex: a running turn holds
    // the storage lock for its whole duration, and this handler runs on
    // the reader thread that routes permission requests.
    {
        let sessions = lock_sessions(sessions);
        let Some(state) = sessions.get(session_id) else {
            reply_error(conn, id, &format!("unknown session: {session_id}"));
            return;
        };
        if *state.busy.lock().expect("busy lock") {
            reply_error(conn, id, "session is busy running a turn");
            return;
        }
        // Durable write (append-only register entry), replayed by
        // session/load and honored on every turn; set_effort validates.
        let mut storage = state.storage.lock().unwrap_or_else(|p| p.into_inner());
        if let Err(e) = tole_cli::session_settings::set_effort(&mut *storage, level(value)) {
            reply_error(conn, id, &format!("storing effort override: {e}"));
            return;
        }
    }
    // The spec reply carries the COMPLETE config state — approval and model
    // entries included, with their live values from the session cache.
    let state = {
        let map = approval_states.lock().expect("approval map");
        match map.get(session_id) {
            Some(st) => st.clone(),
            None => {
                reply_error(conn, id, &format!("unknown session: {session_id}"));
                return;
            }
        }
    };
    *state
        .current_effort
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = value.to_string();
    let current = state
        .current_model
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let auto = *state.auto_write.lock().unwrap_or_else(|p| p.into_inner());
    let mut result = json!({});
    if let Some(opts) = config_options_for(&current, models, auto, value) {
        result["configOptions"] = Value::Array(opts);
    }
    reply(conn, id, result);
}

/// The register level for a selector value: `unset` clears the override
/// (`None` — the session goes back to the process default), anything else is
/// the level itself.
fn level(value: &str) -> Option<&str> {
    (value != "unset").then_some(value)
}
