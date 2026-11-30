//! The client's request id on a prompt (#1355): its shape, what a repeat of it
//! means, and the 409 a repeat can earn. The id is recorded on the user message
//! of the turn (`tole_core::turn::transcript::REQUEST_ID`), so a repeat is found
//! in the log, also after a restart; nothing is kept in memory.
use serde_json::{json, Value};
use tole_core::entry::Entry;
use tole_core::turn::transcript::submitted;

fn process_secrets() -> tole_core::secrets::SecretSet {
    crate::provider_chain::process_secrets(&crate::config_apply::real_env)
}

/// Longest request id, in bytes; its characters are `A-Za-z0-9._:-`.
pub const MAX_LEN: usize = 128;
const PREFIX: &str = "request id: ";

/// The `request_id` of a prompt body: `None` when the field is absent or null,
/// the message of a 400 when it is not a string of the allowed shape.
pub fn from_body(req: &Value) -> Result<Option<&str>, String> {
    let ok = |s: &&str| {
        (1..=MAX_LEN).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
    };
    match req.get("request_id") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .filter(ok)
            // The log stores the id redacted. An id the redaction would change
            // (it looks like a key or a token) could never be found again, so
            // a retry would run the turn twice: refuse it.
            .filter(|s| process_secrets().redact(s) == *s)
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "request_id must be 1 to {MAX_LEN} characters of A-Za-z0-9._:-, \
                     and must not look like a secret"
                )
            }),
    }
}

/// What the log says about a request id that arrives again: `None` for an id
/// this session has not seen. `Ok((answer, entry))` is the original answer and
/// the id of the user entry it answers; `Err` is a conflict message for
/// [`conflict_body`]. `running` says a turn holds the session now, so an id
/// without an answer is that turn.
pub fn replay(
    entries: &[Entry],
    id: &str,
    prompt: &str,
    running: bool,
) -> Option<Result<(String, String), String>> {
    let sub = submitted(entries, id)?;
    let entry = sub.entry.id.as_str();
    // The log holds the prompt as stored: redacted.
    let prompt = process_secrets().redact(prompt);
    let prompt = prompt.as_ref();
    let conflict = |reason: &str| Err(format!("{PREFIX}{reason}: {entry}"));
    Some(match sub.answer {
        _ if !sub.is_prompt(prompt) => conflict("different_prompt"),
        Some(text) => Ok((text.to_string(), entry.to_string())),
        None if running => conflict("running"),
        None => conflict("no_answer"),
    })
}

/// The `409` of a conflict message from [`replay`]; `None` for any other message.
pub fn conflict_body(message: &str) -> Option<(u16, Value)> {
    let (reason, entry) = message.strip_prefix(PREFIX)?.split_once(": ")?;
    let error = match reason {
        "running" => "a turn for this request_id is still running",
        "different_prompt" => "request_id was already used with a different prompt",
        _ => "the turn for this request_id ended without an answer",
    };
    Some((
        409,
        json!({"error": error, "reason": reason, "entry": entry}),
    ))
}
