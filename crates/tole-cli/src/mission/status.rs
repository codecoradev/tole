//! `tole mission status <session-id>` (#1494): what a mission session has
//! used and what is left, read-only. The session is replayed with
//! `open_read_only`: it takes no writer lock and writes nothing, so it is safe
//! next to a running mission.

use anyhow::{Context, Result};
use tole_core::storage::{JsonlStorage, Storage};

use super::warn::human;

/// The lines of the report for a replayed session.
pub fn lines(s: &JsonlStorage) -> Vec<String> {
    let summary = s.get_register("fact", "mission");
    let field = |k: &str| {
        summary
            .as_ref()
            .and_then(|v| v.get(k))
            .and_then(|v| v.as_u64())
    };
    let ceiling = |k: &str| {
        summary
            .as_ref()
            .and_then(|v| v["budget"].get(k))
            .and_then(|v| v.as_u64())
    };
    let steps = tole_core::transcript::provider_steps(s.usages());
    let tokens = tole_core::transcript::tokens_in_out(s.usages());
    let mut out = vec![format!(
        "status:  {}",
        summary
            .as_ref()
            .and_then(|v| v["status"].as_str())
            .unwrap_or("no summary yet (running, or interrupted before it settled)")
    )];
    out.push(match ceiling("max_steps") {
        Some(m) => format!(
            "steps:   {steps}/{m} used, {} left; resume with --max-steps >= {} or +N",
            m.saturating_sub(steps),
            steps.saturating_add(1)
        ),
        None => format!("steps:   {steps} used (no ceiling recorded)"),
    });
    out.push(match ceiling("max_tokens") {
        Some(m) => format!(
            "tokens:  {}/{} used, {} left (prompt incl. cached + completion); resume with --max-tokens >= {} or +N",
            human(tokens),
            human(m),
            human(m.saturating_sub(tokens)),
            tokens.saturating_add(1)
        ),
        None => format!("tokens:  {} used (no ceiling recorded)", human(tokens)),
    });
    out.push(match (field("wall_seconds"), ceiling("max_minutes")) {
        (Some(w), Some(m)) => format!(
            "minutes: {}/{m} in the last run (each resume restarts the clock)",
            w / 60
        ),
        _ => "minutes: unknown (each resume restarts the clock)".into(),
    });
    let last = s
        .entries()
        .last()
        .filter(|e| e.kind.as_str() == tole_core::entry::EntryType::ERROR);
    if let Some(e) = last {
        let text = |k: &str| e.payload[k].as_str().unwrap_or("");
        out.push(format!("stalled: {}: {}", text("error"), text("detail")));
    }
    out
}

/// Print the report of session `id` of `dir`.
pub fn print(dir: &std::path::Path, id: &str) -> Result<()> {
    if !tole_core::storage::is_valid_session_id(id) {
        anyhow::bail!("invalid session id {id:?}");
    }
    let path = dir.join(format!("{id}.jsonl"));
    anyhow::ensure!(
        path.exists(),
        "session {id} not found at {}",
        path.display()
    );
    let s = JsonlStorage::open_read_only(&path).context("replaying session log")?;
    println!("session: {id}");
    lines(&s).iter().for_each(|l| println!("{l}"));
    Ok(())
}

/// The merged allow list at mission start (#1493), truncated past 8 patterns.
/// No `mission: ` prefix on purpose: it would collide with the
/// `mission: session <id>` line the status flow scrapes.
pub fn allow_line(patterns: &[String]) -> String {
    let head: Vec<&str> = patterns.iter().take(8).map(String::as_str).collect();
    let more = if patterns.len() > 8 { "…" } else { "" };
    format!(
        "tole: effective allow patterns ({}): {}{more}",
        patterns.len(),
        head.join(", ")
    )
}
