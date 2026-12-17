//! Debug-gated per-provider-call prefix fingerprint (#1472).
//!
//! Computes a byte-stable SHA-256 hash over the canonical compact JSON of a
//! chat-completions request's `messages` array. Gated behind `TOLE_VERBOSE`
//! (`crate::sandbox::report::VERBOSE_ENV`) so default runs pay only a single
//! boolean check and emit no log output.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::Write as _;

/// Number of lowercase hex characters logged and recorded per call.
pub const SHORT_HEX_LEN: usize = 16;

/// Adapter that feeds written bytes directly into a [`Sha256`] hasher without
/// buffering the serialized JSON in memory.
struct HashWriter(Sha256);

impl std::io::Write for HashWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Write `v` as compact canonical JSON (recursively key-sorted objects, no
/// insignificant whitespace) directly into `w`. Guarantees byte-stable output
/// even if a downstream feature enables `serde_json/preserve_order`.
fn write_canonical_json(w: &mut impl std::io::Write, v: &Value) {
    match v {
        Value::Array(items) => {
            let _ = w.write_all(b"[");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    let _ = w.write_all(b",");
                }
                write_canonical_json(w, item);
            }
            let _ = w.write_all(b"]");
        }
        Value::Object(map) => {
            let _ = w.write_all(b"{");
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_unstable_by_key(|(a, _)| *a);
            for (i, (k, val)) in entries.iter().enumerate() {
                if i > 0 {
                    let _ = w.write_all(b",");
                }
                let _ = serde_json::to_writer(&mut *w, k);
                let _ = w.write_all(b":");
                write_canonical_json(w, val);
            }
            let _ = w.write_all(b"}");
        }
        scalar => {
            let _ = serde_json::to_writer(w, scalar);
        }
    }
}

/// SHA-256 hex digest (64 lowercase hex characters) over the canonical JSON
/// encoding of `messages`.
pub fn messages_fingerprint(messages: &[Value]) -> String {
    let mut writer = HashWriter(Sha256::new());
    let _ = writer.write_all(b"[");
    for (i, msg) in messages.iter().enumerate() {
        if i > 0 {
            let _ = writer.write_all(b",");
        }
        write_canonical_json(&mut writer, msg);
    }
    let _ = writer.write_all(b"]");
    let digest = writer.0.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// First [`SHORT_HEX_LEN`] (16) lowercase hex digits of `fingerprint`.
pub fn short_hex(fingerprint: &str) -> &str {
    &fingerprint[..fingerprint.len().min(SHORT_HEX_LEN)]
}

/// Format the one-line debug log message for one outgoing provider call.
pub fn format_log_line(fingerprint: &str, messages_len: u64) -> String {
    format!(
        "debug: provider call fingerprint={} msgs={messages_len}",
        short_hex(fingerprint)
    )
}

/// Compute the debug fingerprint log line for a request `body` when `enabled`
/// is `true`. Returns `None` immediately without hashing when `enabled` is
/// `false`.
pub fn debug_log_line_for_body(body: &Value, enabled: bool) -> Option<String> {
    if !enabled {
        return None;
    }
    let msgs = body
        .get("messages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let fp = messages_fingerprint(msgs);
    Some(format_log_line(&fp, msgs.len() as u64))
}

/// Whether the process environment enables provider-call fingerprint logging
/// (reuses the workspace `TOLE_VERBOSE` switch).
pub(crate) fn enabled_in(env: &dyn Fn(&str) -> Option<String>) -> bool {
    env(crate::sandbox::report::VERBOSE_ENV)
        .is_some_and(|v| crate::sandbox::report::verbose_value(&v))
}

#[cfg(test)]
#[path = "../../tests/unit/provider_fingerprint_tests.rs"]
mod tests;
