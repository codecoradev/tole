//! Measuring a delegated child: its own usage, read from its agent dir.

use std::path::Path;

use serde_json::Value;
use tole_core::delegation::Spend;

/// Largest total of session files the parent reads to measure a child.
pub const MAX_MEASURED_BYTES: u64 = 256 * 1024 * 1024;

/// A node's measured own usage: its agent dir's session usage records.
/// `None` when they cannot be read safely (the caller charges the carve):
/// a session entry that is not a regular file (a symlink, a device) or
/// session files larger than [`MAX_MEASURED_BYTES`] together; the child
/// can write its own agent dir, so sizes are checked before any read.
pub fn measured(agent_dir: &Path) -> Option<Spend> {
    let mut found = false;
    let mut s = Spend::default();
    let mut total: u64 = 0;
    let sessions = agent_dir.join("sessions");
    if !std::fs::symlink_metadata(&sessions).ok()?.is_dir() {
        return None;
    }
    for e in std::fs::read_dir(&sessions).ok()? {
        let p = e.ok()?.path();
        if p.extension().is_none_or(|x| x != "jsonl") {
            continue;
        }
        let meta = std::fs::symlink_metadata(&p).ok()?;
        total = total.saturating_add(meta.len());
        if !meta.is_file() || total > MAX_MEASURED_BYTES {
            return None;
        }
        // Opened without blocking or following a link, and checked again
        // on the open file: the child may swap the entry after the stat.
        let bytes = tole_core::delegation_report::read_plain_file(&p, MAX_MEASURED_BYTES)
            .ok()
            .flatten()?;
        let usages = usage_records(&bytes);
        s.tokens = s
            .tokens
            .saturating_add(tole_core::transcript::tokens_in_out(&usages));
        let steps = tole_core::transcript::provider_steps(&usages);
        s.steps = s
            .steps
            .saturating_add(u32::try_from(steps).unwrap_or(u32::MAX));
        found = true;
    }
    found.then_some(s)
}

/// The usage rows of a session file's bytes (`{"kind":"usage",...}` lines);
/// any other or malformed line is skipped.
fn usage_records(bytes: &[u8]) -> Vec<tole_core::storage::UsageRecord> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v.get("kind").and_then(Value::as_str) == Some("usage"))
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect()
}
