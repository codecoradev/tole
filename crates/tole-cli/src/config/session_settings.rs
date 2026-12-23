//! A session's durable settings (#525): the registers that make a session
//! keep its model, reasoning effort and name across faces and resumes, and
//! the forced-compaction request.
//!
//! One place owns the register names and the writers, so the TUI's `/model`,
//! `/effort`, `/name` and `/compact`, and ACP's model picker, write the same
//! registers the same way, and the readers (`turn_runner::session_model`,
//! `session_effort`, `status`) read what they wrote. Settings are append-only
//! register entries, like everything else in the log: a change is a new entry,
//! never an edit.

use tole_core::register::RegisterWrite;
use tole_core::storage::{Commit, Storage, StorageError};

/// The session's model override (`fact/model`).
pub const MODEL: (&str, &str) = ("fact", "model");
/// The session's reasoning-effort override (`fact/reasoning_effort`).
pub const EFFORT: (&str, &str) = ("fact", "reasoning_effort");
/// The session's name (`fact/session_name`); wins over the header alias.
pub const NAME: (&str, &str) = ("fact", "session_name");

/// A model id or session name that is safe to store and show: non-blank,
/// bounded, no control characters.
pub fn clean_label(what: &str, raw: &str) -> Result<String, String> {
    let v = raw.trim();
    if v.is_empty() || v.chars().count() > 120 || v.chars().any(char::is_control) {
        return Err(format!("invalid {what}"));
    }
    Ok(v.to_string())
}

fn commit(s: &mut dyn Storage, w: RegisterWrite) -> Result<(), StorageError> {
    s.commit(Commit::new().register(w)).map(|_| ())
}

/// Store `id` as the session's model, as given (the caller validated it:
/// the TUI with [`set_model`], ACP against its model list).
pub fn write_model(s: &mut dyn Storage, id: &str) -> Result<(), StorageError> {
    commit(
        s,
        RegisterWrite::set(MODEL.0, MODEL.1, serde_json::json!(id)),
    )
}

/// The TUI's model switch: validate the label, then store it.
pub fn set_model(s: &mut dyn Storage, id: &str) -> Result<(), String> {
    let id = clean_label("model id", id)?;
    write_model(s, &id).map_err(|e| format!("storage error: {e}"))
}

/// Set the reasoning effort (`Some`, validated) or clear the override
/// (`None`: the session goes back to the process default).
pub fn set_effort(s: &mut dyn Storage, level: Option<&str>) -> Result<(), String> {
    let write = match level {
        Some(l) => {
            let l = tole_core::openai::parse_reasoning_effort(l)?;
            RegisterWrite::set(EFFORT.0, EFFORT.1, serde_json::json!(l))
        }
        None => RegisterWrite::delete(EFFORT.0, EFFORT.1),
    };
    commit(s, write).map_err(|e| format!("storage error: {e}"))
}

/// Rename the session (the header alias stays as history; the register is the
/// rename).
pub fn set_name(s: &mut dyn Storage, name: &str) -> Result<(), String> {
    let n = clean_label("name", name)?;
    commit(s, RegisterWrite::set(NAME.0, NAME.1, serde_json::json!(n)))
        .map_err(|e| format!("storage error: {e}"))
}

/// The forced pass of #481: the next prompt compacts first (when compaction
/// is enabled). Not a mid-turn compaction.
pub fn request_compaction(s: &mut dyn Storage) -> Result<(), String> {
    tole_core::compaction::mark_overflow(s).map_err(|e| format!("storage error: {e}"))
}

#[cfg(test)]
#[path = "../../tests/unit/session_settings_tests.rs"]
mod tests;
