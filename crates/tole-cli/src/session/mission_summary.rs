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
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tole_core::storage::{Commit, JsonlStorage, Storage};

    fn usage_row(prompt: u64, cached: u64) -> UsageRecord {
        UsageRecord {
            id: String::new(),
            entry_id: "e_1".into(),
            usage: json!({
                "prompt_tokens": prompt,
                "completion_tokens": 25,
                "prompt_tokens_details": { "cached_tokens": cached },
            }),
            cost_usd: None,
        }
    }

    #[test]
    fn summary_builder_computes_exact_cache_stats_from_fabricated_ledger() {
        let dir = crate::test_dir::TestDir::new("tole-mission-cache-summary");
        let mut storage = JsonlStorage::create(&dir, "m-cache", None).unwrap();
        for (prompt, cached) in [(1000, 0), (1500, 1000), (2000, 1800)] {
            storage
                .commit(Commit::new().usage(usage_row(prompt, cached)))
                .unwrap();
        }

        let stats = cache_summary(storage.usages()).expect("usage entries present");
        assert_eq!(
            stats,
            CacheSummary {
                cached_tokens: 2800,
                prompt_tokens: 4500,
                full_misses: 1,
                requests: 3,
            }
        );
        // 2800 * 100 / 4500 = 62.222... -> rounds to 62
        assert_eq!(stats.cache_hit_pct(), 62);

        let line = format_summary_line(2, 3, 1, 42, Some(&stats));
        assert_eq!(
            line,
            "turns: 2  steps: 3  verify failures: 1  wall: 42s  cache: 2800/4500 (62%), full misses: 1/3"
        );
    }

    #[test]
    fn summary_with_empty_ledger_keeps_old_format_unchanged() {
        let dir = crate::test_dir::TestDir::new("tole-mission-cache-empty");
        let storage = JsonlStorage::create(&dir, "m-empty", None).unwrap();

        assert_eq!(cache_summary(storage.usages()), None);
        let line = format_summary_line(1, 0, 0, 5, cache_summary(storage.usages()).as_ref());
        assert_eq!(line, "turns: 1  steps: 0  verify failures: 0  wall: 5s");
    }

    #[test]
    fn rounding_zero_prompt_and_missing_details_edge_cases() {
        // Zero prompt tokens: 0%, no division by zero.
        let zero = cache_summary(&[usage_row(0, 0)]).unwrap();
        assert_eq!(zero.cache_hit_pct(), 0);
        assert_eq!(
            format_summary_line(1, 1, 0, 1, Some(&zero)),
            "turns: 1  steps: 1  verify failures: 0  wall: 1s  cache: 0/0 (0%), full misses: 1/1"
        );

        // Half-up rounding: 2/3 = 66.67% -> 67%, 1/200 = 0.5% -> 1%.
        assert_eq!(
            cache_summary(&[usage_row(3, 2)]).unwrap().cache_hit_pct(),
            67
        );
        assert_eq!(
            cache_summary(&[usage_row(200, 1)]).unwrap().cache_hit_pct(),
            1
        );
        assert_eq!(
            cache_summary(&[usage_row(3, 1)]).unwrap().cache_hit_pct(),
            33
        );

        // Missing prompt_tokens_details is UNKNOWN, not a miss: the step
        // drops out of the rate entirely (no dilution).
        let no_details = UsageRecord {
            id: String::new(),
            entry_id: "e_1".into(),
            usage: json!({ "prompt_tokens": 500, "completion_tokens": 10 }),
            cost_usd: None,
        };
        assert_eq!(cache_summary(std::slice::from_ref(&no_details)), None);
        let wire_only = UsageRecord {
            id: String::new(),
            entry_id: "e_2".into(),
            usage: json!({ "tole_wire": { "system_chars": 10, "tools_chars": 0, "history_chars": 5, "messages": 1 } }),
            cost_usd: None,
        };
        assert_eq!(cache_summary(std::slice::from_ref(&wire_only)), None);
        let mixed = cache_summary(&[wire_only, no_details, usage_row(500, 400)]).unwrap();
        assert_eq!(
            mixed,
            CacheSummary {
                cached_tokens: 400,
                prompt_tokens: 500,
                full_misses: 0,
                requests: 1,
            }
        );
        assert_eq!(
            format_summary_line(1, 2, 0, 10, Some(&mixed)),
            "turns: 1  steps: 2  verify failures: 0  wall: 10s  cache: 400/500 (80%), full misses: 0/1"
        );
    }
}
