//! Unit tests of `provider::fingerprint` (moved to `tests/unit` for the size guard).

use super::*;
use serde_json::json;

#[test]
fn fingerprint_is_deterministic_and_key_order_invariant() {
    let a = vec![
        json!({"role": "system", "content": "You are tole."}),
        json!({"role": "user", "content": "hi", "extra": {"b": 2, "a": 1}}),
    ];
    let b = vec![
        json!({"content": "You are tole.", "role": "system"}),
        json!({"extra": {"a": 1, "b": 2}, "content": "hi", "role": "user"}),
    ];
    let h1 = messages_fingerprint(&a);
    let h2 = messages_fingerprint(&b);
    assert_eq!(h1, h2);
    assert_eq!(h1.len(), 64);
    assert!(h1.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
}

#[test]
fn fingerprint_changes_when_messages_differ() {
    let base = vec![json!({"role": "user", "content": "hello"})];
    let edited = vec![json!({"role": "user", "content": "hello!"})];
    let extended = vec![
        json!({"role": "user", "content": "hello"}),
        json!({"role": "assistant", "content": "hi"}),
    ];
    let h_base = messages_fingerprint(&base);
    assert_ne!(h_base, messages_fingerprint(&edited));
    assert_ne!(h_base, messages_fingerprint(&extended));
}

#[test]
fn debug_flag_off_produces_no_log_line_and_on_formats_expected_line() {
    let body = json!({
        "model": "m",
        "messages": [
            {"role": "system", "content": "sys"},
            {"role": "user", "content": "hi"}
        ]
    });
    assert_eq!(debug_log_line_for_body(&body, false), None);

    let expected_fp = messages_fingerprint(body["messages"].as_array().unwrap());
    let expected_line = format!(
        "debug: provider call fingerprint={} msgs=2",
        &expected_fp[..16]
    );
    assert_eq!(debug_log_line_for_body(&body, true), Some(expected_line));
}

#[test]
fn missing_messages_key_hashes_empty_array_without_panicking() {
    let empty_fp = messages_fingerprint(&[]);
    assert_eq!(
        debug_log_line_for_body(&json!({}), true),
        Some(format!(
            "debug: provider call fingerprint={} msgs=0",
            &empty_fp[..16]
        ))
    );
}

#[test]
fn env_switch_reuses_tole_verbose() {
    let env = |v: Option<&'static str>| {
        move |k: &str| {
            (k == crate::sandbox::report::VERBOSE_ENV)
                .then_some(v)
                .flatten()
                .map(String::from)
        }
    };
    assert!(!enabled_in(&env(None)));
    assert!(!enabled_in(&env(Some(""))));
    assert!(!enabled_in(&env(Some("0"))));
    assert!(!enabled_in(&env(Some("false"))));
    assert!(enabled_in(&env(Some("1"))));
    assert!(enabled_in(&env(Some("true"))));
    assert!(enabled_in(&env(Some(" yes "))));
}
