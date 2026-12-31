use super::*;

fn rec(usage: Value) -> UsageRecord {
    UsageRecord {
        id: String::new(),
        entry_id: "e".into(),
        usage,
        cost_usd: None,
    }
}

fn wire(sys: u64, tools: u64, hist: u64) -> Value {
    json!({"system_chars": sys, "tools_chars": tools, "history_chars": hist, "messages": 3})
}

#[test]
fn no_usages_is_all_unknown_and_does_not_panic() {
    let r = usage_report(&[]);
    assert_eq!(r.steps, 0);
    assert!(!r.cached_known && !r.reasoning_known);
    assert_eq!(r.cache_hit_rate, None);
    assert!(r.wire_first.is_none() && r.wire_last.is_none());
    let text = r.render_lines().join("\n");
    assert!(text.contains("steps:   0"));
    assert!(text.contains("hit rate n/a"));
    assert!(text.contains("wire:    n/a"));
    let j = r.to_json();
    assert_eq!(j["steps"], json!(0));
    assert_eq!(j["cached_tokens"], Value::Null);
    assert_eq!(j["wire"], Value::Null);
}

#[test]
fn usages_without_tole_wire_render_na_not_zero() {
    let r = usage_report(&[
        rec(json!({"prompt_tokens": 100, "completion_tokens": 10})),
        rec(json!({"prompt_tokens": 50, "completion_tokens": 5})),
    ]);
    assert_eq!(r.steps, 2);
    assert_eq!((r.prompt_tokens, r.completion_tokens), (150, 15));
    assert!(r.wire_first.is_none());
    let text = r.render_lines().join("\n");
    assert!(text.contains("wire:    n/a"), "{text}");
    assert!(text.contains("n/a reasoning / n/a cached"), "{text}");
    assert_eq!(r.to_json()["wire"], Value::Null);
}

#[test]
fn wire_first_last_and_growth() {
    let r = usage_report(&[
        rec(json!({"prompt_tokens": 10, "tole_wire": wire(100, 900, 50)})),
        rec(json!({"prompt_tokens": 10, "tole_wire": wire(100, 900, 150)})),
        rec(json!({"prompt_tokens": 10, "tole_wire": wire(100, 900, 250)})),
    ]);
    let (f, l) = (r.wire_first.unwrap(), r.wire_last.unwrap());
    assert_eq!((f.prefix_chars, f.history_chars), (1000, 50));
    assert_eq!((l.prefix_chars, l.history_chars), (1000, 250));
    assert_eq!(r.history_growth_per_step, Some(100.0));
    let j = r.to_json();
    assert_eq!(j["wire"]["first"]["history_chars"], json!(50));
    assert_eq!(j["wire"]["last"]["prefix_chars"], json!(1000));
    assert_eq!(j["wire"]["history_growth_per_step"], json!(100.0));
    assert!(r.render_lines().join("\n").contains("+100.0 chars/step"));
}

#[test]
fn wire_only_rows_do_not_count_as_provider_steps() {
    let wire_only = rec(json!({"tole_wire": wire(1, 2, 3)}));
    assert!(!reports_provider_usage(&wire_only));
    assert!(reports_provider_usage(&rec(json!({"prompt_tokens": 1}))));
    assert!(
        reports_provider_usage(&rec(json!({}))),
        "empty object counted before #211"
    );
    assert!(reports_provider_usage(&rec(
        json!({"prompt_tokens": 1, "tole_wire": wire(1, 2, 3)})
    )));
    let mixed = [
        rec(json!({"prompt_tokens": 5, "tole_wire": wire(1, 2, 3)})),
        wire_only.clone(),
        rec(json!({"prompt_tokens": 7})),
    ];
    assert_eq!(provider_steps(&mixed), 2);
    let r = usage_report(&mixed);
    assert_eq!(r.steps, 2);
    assert_eq!(r.prompt_tokens, 12);
    // Wire points still span ALL rows that carry tole_wire.
    assert!(r.wire_first.is_some() && r.wire_last.is_some());
}

#[test]
fn single_wire_step_has_no_growth() {
    let r = usage_report(&[rec(json!({"tole_wire": wire(1, 2, 3)}))]);
    assert!(r.wire_first.is_some());
    assert_eq!(r.history_growth_per_step, None);
    assert!(r.render_lines().join("\n").contains("growth: n/a"));
    // A wire-only record carries no tokens: they read 0 / unknown.
    assert_eq!((r.prompt_tokens, r.completion_tokens), (0, 0));
    assert!(!r.cached_known);
}

#[test]
fn records_without_wire_between_wired_ones_use_real_step_distance() {
    // Wire on steps 0 and 3 (the middle ones predate/lack it).
    let r = usage_report(&[
        rec(json!({"tole_wire": wire(0, 0, 10)})),
        rec(json!({"prompt_tokens": 1})),
        rec(json!({"prompt_tokens": 1})),
        rec(json!({"tole_wire": wire(0, 0, 40)})),
    ]);
    assert_eq!(r.history_growth_per_step, Some(10.0));
}

#[test]
fn cached_tokens_under_each_key_name() {
    let cases = [
        json!({"prompt_tokens": 100, "prompt_tokens_details": {"cached_tokens": 40}}),
        json!({"prompt_tokens": 100, "prompt_tokens_details": {"cached_read_tokens": 40}}),
        json!({"prompt_tokens": 100, "cached_tokens": 40}),
        json!({"prompt_tokens": 100, "cache_read_input_tokens": 40}),
        json!({"prompt_tokens": 100, "prompt_cache_hit_tokens": 40}),
    ];
    for c in cases {
        let r = usage_report(&[rec(c.clone())]);
        assert!(r.cached_known, "{c}");
        assert_eq!(r.cached_tokens, 40, "{c}");
        assert_eq!(r.cache_hit_rate, Some(0.4), "{c}");
    }
}

#[test]
fn cached_key_preference_and_real_trace_shape() {
    // Shape archived in evals/traces/glm: both keys, same value;
    // cached_tokens wins when they disagree.
    let r = usage_report(&[rec(json!({
        "prompt_tokens": 3638,
        "completion_tokens": 36,
        "completion_tokens_details": {"reasoning_tokens": 22},
        "prompt_tokens_details": {"cache_write_tokens": 0,
                                   "cached_read_tokens": 3584, "cached_tokens": 3500},
    }))]);
    assert_eq!(r.cached_tokens, 3500);
    assert_eq!(r.reasoning_tokens, 22);
    assert!(r.reasoning_known);
}

#[test]
fn rate_ignores_steps_without_cache_info_and_missing_prompt() {
    let r = usage_report(&[
        rec(json!({"prompt_tokens": 1000})), // no cache info
        rec(json!({"prompt_tokens": 100, "cached_tokens": 50})),
        rec(json!({"cached_tokens": 5})), // no prompt tokens
    ]);
    assert_eq!(r.prompt_tokens, 1100);
    assert_eq!(r.cached_tokens, 55);
    // 55 cached over the 100 prompt tokens of the steps that reported.
    assert_eq!(r.cache_hit_rate, Some(0.55));
    // Zero prompt among reporting steps: no rate (no division by 0).
    let z = usage_report(&[rec(json!({"cached_tokens": 5}))]);
    assert!(z.cached_known);
    assert_eq!(z.cache_hit_rate, None);
}

#[test]
fn malformed_fields_are_ignored() {
    let r = usage_report(&[
        rec(json!({"prompt_tokens": "many", "tole_wire": {"system_chars": 1}})),
        rec(json!("not an object")),
    ]);
    assert_eq!(r.steps, 2);
    assert_eq!(r.prompt_tokens, 0);
    assert!(r.wire_first.is_none());
}

#[test]
fn missing_messages_is_unknown_not_zero() {
    let r = usage_report(&[rec(
        json!({"tole_wire": {"system_chars": 1, "tools_chars": 2, "history_chars": 3}}),
    )]);
    let w = r.wire_first.expect("wire point without messages is kept");
    assert_eq!(w.messages, None);
    assert_eq!(wire_json(&w)["messages"], Value::Null);
}

// ---- per-turn stats (#379) ----

fn entry(seq: u64, kind: &str, payload: Value) -> Entry {
    Entry {
        seq,
        id: format!("e_{seq}"),
        parent_id: None,
        kind: tole_core::entry::EntryType::from_string(kind),
        timestamp: 0,
        payload,
    }
}

fn user(seq: u64) -> Entry {
    entry(seq, "message", json!({"role": "user", "text": "hi"}))
}

fn assistant(seq: u64) -> Entry {
    entry(seq, "message", json!({"role": "assistant", "text": "ok"}))
}

fn rec_at(entry_id: &str, usage: Value) -> UsageRecord {
    UsageRecord {
        id: String::new(),
        entry_id: entry_id.into(),
        usage,
        cost_usd: None,
    }
}

#[test]
fn usage_is_grouped_by_user_turn_and_summed() {
    let entries = vec![
        user(1),
        assistant(2),
        user(3),
        // The stop gate's own feedback does not open a turn.
        entry(
            4,
            "message",
            json!({"role": "user", "text": "gate", "stop_gate_feedback": true}),
        ),
        assistant(5),
    ];
    let usages = vec![
        rec_at("e_1", json!({"prompt_tokens": 10, "completion_tokens": 2})),
        rec_at("e_3", json!({"prompt_tokens": 20, "completion_tokens": 4})),
        rec_at("e_4", json!({"prompt_tokens": 30, "completion_tokens": 6})),
    ];
    let t = turn_stats(&entries, &usages);
    assert_eq!(t.len(), 2);
    assert_eq!(
        (t[0].turn, t[0].user_entry.as_str(), t[0].steps),
        (1, "e_1", 1)
    );
    assert_eq!((t[0].input_tokens, t[0].output_tokens), (Some(10), Some(2)));
    assert_eq!(
        (t[1].turn, t[1].user_entry.as_str(), t[1].steps),
        (2, "e_3", 2)
    );
    assert_eq!(
        (t[1].input_tokens, t[1].output_tokens),
        (Some(50), Some(10))
    );
}

#[test]
fn a_soft_interrupt_does_not_open_a_turn() {
    let entries = vec![
        user(1),
        entry(
            2,
            "message",
            json!({"role": "user", "text": "steer", "interrupt": true}),
        ),
        assistant(3),
    ];
    let t = turn_stats(&entries, &[rec_at("e_3", json!({"prompt_tokens": 4}))]);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].input_tokens, Some(4));
}

#[test]
fn rows_with_only_tole_keys_are_not_provider_steps() {
    let route_only = rec(json!({"tole_route": {"provider": "reserve"}}));
    let wire_and_route = rec(json!({"tole_wire": wire(1, 2, 3), "tole_route": {"provider": "p"}}));
    let real = rec(json!({"prompt_tokens": 4, "tole_route": {"provider": "p"}}));
    assert!(!reports_provider_usage(&route_only));
    assert!(!reports_provider_usage(&wire_and_route));
    assert!(reports_provider_usage(&real));
    assert_eq!(provider_steps(&[route_only, wire_and_route, real]), 1);
}

#[test]
fn unknown_stays_unknown_never_zero() {
    let entries = vec![user(1), assistant(2), user(3), assistant(4)];
    let usages = vec![
        // Turn 1: prompt reported, nothing else.
        rec_at("e_1", json!({"prompt_tokens": 7})),
        // Turn 2: wire-only row — no provider usage at all.
        rec_at("e_3", json!({"tole_wire": wire(1, 2, 3)})),
    ];
    let t = turn_stats(&entries, &usages);
    assert_eq!(t[0].input_tokens, Some(7));
    assert_eq!(t[0].output_tokens, None);
    assert_eq!(t[0].cache_read_tokens, None);
    assert_eq!(t[0].cache_write_tokens, None);
    assert_eq!(t[0].reasoning_tokens, None);
    assert_eq!(t[0].cost_usd, None);
    assert_eq!(t[1].steps, 0);
    assert_eq!(t[1].input_tokens, None);
    let j = t[1].to_json();
    assert_eq!(j["input_tokens"], Value::Null);
    assert_eq!(j["cost_usd"], Value::Null);
    assert!(
        t[1].render_line().contains("n/a in / n/a out"),
        "{}",
        t[1].render_line()
    );
}

#[test]
fn a_step_that_reports_nothing_does_not_hide_the_one_that_does() {
    let entries = vec![user(1), assistant(2)];
    let usages = vec![
        rec_at("e_1", json!({"prompt_tokens": 5, "cached_tokens": 3})),
        rec_at("e_2", json!({"prompt_tokens": 6})),
    ];
    let t = turn_stats(&entries, &usages);
    assert_eq!(t[0].steps, 2);
    assert_eq!(t[0].input_tokens, Some(11));
    // Only one step reported the cache: its value, not a diluted sum.
    assert_eq!(t[0].cache_read_tokens, Some(3));
}

#[test]
fn cache_write_and_cost_are_read_from_known_variants() {
    let entries = vec![user(1)];
    let mut a = rec_at("e_1", json!({"cache_creation_input_tokens": 4}));
    a.cost_usd = Some(0.25);
    let mut b = rec_at(
        "e_1",
        json!({"prompt_tokens_details": {"cache_write_tokens": 6}}),
    );
    b.cost_usd = Some(0.5);
    let t = turn_stats(&entries, &[a, b]);
    assert_eq!(t[0].cache_write_tokens, Some(10));
    assert_eq!(t[0].cost_usd, Some(0.75));
}

#[test]
fn old_and_odd_sessions_still_fold() {
    // No usage at all (a session recorded before usage existed).
    let t = turn_stats(&[user(1), assistant(2)], &[]);
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].steps, t[0].input_tokens), (0, None));
    // No turn at all.
    assert!(turn_stats(&[], &[rec_at("e_1", json!({"prompt_tokens": 1}))]).is_empty());
    assert!(turn_lines(&[], &[]).is_empty());
    // A row attached to an unknown entry is ignored, not guessed.
    let t = turn_stats(&[user(1)], &[rec_at("e_99", json!({"prompt_tokens": 9}))]);
    assert_eq!(t[0].input_tokens, None);
}

#[test]
fn stats_survive_a_restart_and_match_the_provider_block_exactly() {
    use tole_core::entry::{EntryType, NewEntry};
    use tole_core::storage::{Commit, JsonlStorage, Storage};
    let dir = crate::test_dir::TestDir::new("tole-turnstats");
    let provider_usage = json!({
        "prompt_tokens": 123,
        "completion_tokens": 45,
        "prompt_tokens_details": {"cached_tokens": 100},
        "completion_tokens_details": {"reasoning_tokens": 8}
    });
    let before = {
        let mut s = JsonlStorage::create(&dir, "ts", None).unwrap();
        let u = s
            .commit(Commit::new().entry(NewEntry::root(
                EntryType::new(EntryType::MESSAGE),
                json!({"role": "user", "text": "hi"}),
            )))
            .unwrap();
        s.commit(Commit::new().usage(UsageRecord {
            id: String::new(),
            entry_id: u[0].id.clone(),
            usage: provider_usage.clone(),
            cost_usd: None,
        }))
        .unwrap();
        turn_stats(s.entries(), s.usages())
    };
    // "Restart": reopen from disk.
    let s = JsonlStorage::open(dir.join("ts.jsonl")).unwrap();
    let after = turn_stats(s.entries(), s.usages());
    assert_eq!(before, after);
    assert_eq!(after.len(), 1);
    let t = &after[0];
    assert_eq!(
        (
            t.input_tokens,
            t.output_tokens,
            t.cache_read_tokens,
            t.reasoning_tokens
        ),
        (Some(123), Some(45), Some(100), Some(8))
    );
    assert_eq!(t.cache_write_tokens, None, "nothing invented");
    let j = usage_json(s.entries(), s.usages());
    assert_eq!(j["turns"][0]["input_tokens"], json!(123));
    assert_eq!(j["turns"][0]["cache_write_tokens"], Value::Null);
    let _ = std::fs::remove_dir_all(&dir);
}
