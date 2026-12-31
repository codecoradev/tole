//! Unit tests of `session/mission_summary.rs` (#1472), included by `#[path]`.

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
