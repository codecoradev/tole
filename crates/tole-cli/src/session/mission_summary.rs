//! Mission-end summary line and ledger cache statistics (#1472).
//!
//! Pure fold over the same `UsageRecord` slice already read by the mission's
//! step and token counters: no file re-read, no second convention.

use serde_json::Value;
use tole_core::storage::UsageRecord;

/// Cached prompt tokens of one usage record. Same preference chain as
/// `usage::cached_of` (OpenAI `prompt_tokens_details.cached_tokens`, the
/// gateway `cached_read_tokens` variant, top-level `cached_tokens`,
/// Anthropic `cache_read_input_tokens`, DeepSeek `prompt_cache_hit_tokens`).
/// Kept local so `usage.rs` stays untouched at its size-guard cap; #1473
/// unifies the two.
fn cached_of(u: &Value) -> Option<u64> {
    u64_at(u, &["prompt_tokens_details", "cached_tokens"])
        .or_else(|| u64_at(u, &["prompt_tokens_details", "cached_read_tokens"]))
        .or_else(|| u64_at(u, &["cached_tokens"]))
        .or_else(|| u64_at(u, &["cache_read_input_tokens"]))
        .or_else(|| u64_at(u, &["prompt_cache_hit_tokens"]))
}

fn u64_at(v: &Value, path: &[&str]) -> Option<u64> {
    let mut cur = v;
    for k in path {
        cur = cur.get(k)?;
    }
    cur.as_u64()
}

/// Prompt-cache statistics aggregated over a mission's provider usage rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheSummary {
    pub cached_tokens: u64,
    pub prompt_tokens: u64,
    pub full_misses: u64,
    pub requests: u64,
}

impl CacheSummary {
    /// Rounded percentage `round(cached_tokens * 100 / prompt_tokens)`, or `0`
    /// when `prompt_tokens == 0`.
    pub fn cache_hit_pct(&self) -> u64 {
        if self.prompt_tokens == 0 {
            0
        } else {
            ((self.cached_tokens as u128 * 100 + self.prompt_tokens as u128 / 2)
                / self.prompt_tokens as u128) as u64
        }
    }

    /// Suffix appended to the mission summary line.
    pub fn format_segment(&self) -> String {
        format!(
            "  cache: {}/{} ({}%), full misses: {}/{}",
            self.cached_tokens,
            self.prompt_tokens,
            self.cache_hit_pct(),
            self.full_misses,
            self.requests,
        )
    }
}

/// Fold a mission's durable usage ledger into cache statistics.
///
/// Counts provider usage entries (`reports_provider_usage`, matching
/// `steps_used` so wire-only `tole_wire` rows are skipped). Only steps that
/// report cache details count: a step without cache info is UNKNOWN, not a
/// miss, and must not dilute the hit rate (the `usage_report` convention).
/// Returns `None` when no step reported cache details.
pub fn cache_summary(usages: &[UsageRecord]) -> Option<CacheSummary> {
    let mut cached_tokens: u64 = 0;
    let mut prompt_tokens: u64 = 0;
    let mut full_misses: u64 = 0;
    let mut requests: u64 = 0;

    for rec in usages {
        if !tole_core::transcript::reports_provider_usage(rec) {
            continue;
        }
        let Some(cached) = cached_of(&rec.usage) else {
            continue;
        };
        let prompt = rec
            .usage
            .get("prompt_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        requests += 1;
        prompt_tokens = prompt_tokens.saturating_add(prompt);
        cached_tokens = cached_tokens.saturating_add(cached);
        if cached == 0 {
            full_misses += 1;
        }
    }

    if requests == 0 {
        None
    } else {
        Some(CacheSummary {
            cached_tokens,
            prompt_tokens,
            full_misses,
            requests,
        })
    }
}

/// Render the mission-end summary line. When `cache` is `None`, the line is
/// byte-identical to the legacy format.
pub fn format_summary_line(
    turns: u64,
    steps: u64,
    verify_failures: u32,
    wall_secs: u64,
    cache: Option<&CacheSummary>,
) -> String {
    let mut line = format!(
        "turns: {turns}  steps: {steps}  verify failures: {verify_failures}  wall: {wall_secs}s"
    );
    if let Some(c) = cache {
        line.push_str(&c.format_segment());
    }
    line
}

/// The mission-end outcome block: session id, status, and the one-line
/// economics readout. Extracted from `mission.rs` (size-guard split).
pub fn print_outcome(done: &crate::mission::MissionOutcome) {
    println!("mission: {}", done.session_id);
    println!("status: {}", done.status);
    println!(
        "{}",
        format_summary_line(
            done.turns,
            done.steps,
            done.verify_failures,
            done.wall_secs,
            done.cache.as_ref(),
        )
    );
    if let Some(line) = super::progress::work_line(&done.summary["work"]) {
        println!("{line}");
    }
}

#[cfg(test)]
#[path = "../../tests/unit/mission_summary_tests.rs"]
mod tests;
