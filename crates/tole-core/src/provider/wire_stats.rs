//! Serialized request-size measurement for OpenAI-compatible bodies.
//!
//! Split out of `openai.rs` (#1472 size-guard compliance): pure functions
//! over the request body, no provider state, so they live alone next to
//! the fingerprint helper module they feed.

use serde_json::{json, Value};

/// Serialized size of one provider request, in CHARACTERS (Unicode
/// scalar values, `chars().count()`, not bytes: tokenizer-free and
/// independent of the script the transcript is written in). Issue #211.
///
/// - `system_chars`: the text of the leading `role:"system"` message's
///   `content` (0 when there is none).
/// - `tools_chars`: the compact JSON serialization of the `tools` array
///   (0 when the body has none).
/// - `history_chars`: the compact JSON serialization of every other
///   message (role/envelope included), summed.
/// - `messages`: the number of messages in the body, system included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireStats {
    pub system_chars: u64,
    pub tools_chars: u64,
    pub history_chars: u64,
    pub messages: u64,
}

impl WireStats {
    /// The stored shape, merged into the usage record under `tole_wire`.
    pub fn to_value(&self) -> Value {
        json!({
            "system_chars": self.system_chars,
            "tools_chars": self.tools_chars,
            "history_chars": self.history_chars,
            "messages": self.messages,
        })
    }
}

/// The `images` references on a user message payload (#212); malformed
/// elements are skipped.
pub(crate) fn image_refs(payload: &Value) -> Vec<crate::image::ImageRef> {
    payload
        .get("images")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(crate::image::ImageRef::from_value)
                .collect()
        })
        .unwrap_or_default()
}

/// Measure a request body as built by `OpenAiProvider::request_body`
/// (before the `stream`/`stream_options` envelope). Pure: the body is
/// only read.
pub fn wire_stats(body: &Value) -> WireStats {
    let chars = |v: &Value| v.to_string().chars().count() as u64;
    let msgs = body
        .get("messages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut system_chars = 0;
    let mut history_chars = 0;
    for (i, m) in msgs.iter().enumerate() {
        if i == 0 && m.get("role").and_then(Value::as_str) == Some("system") {
            system_chars = m
                .get("content")
                .and_then(Value::as_str)
                .map(|s| s.chars().count() as u64)
                .unwrap_or(0);
        } else {
            history_chars += chars(m);
        }
    }
    let tools_chars = body.get("tools").map(chars).unwrap_or(0);
    WireStats {
        system_chars,
        tools_chars,
        history_chars,
        messages: msgs.len() as u64,
    }
}
