use super::*;
use serde_json::{json, Value};

// The one test of this file that needs the private `fit`; the rest of the
// event tests are in `tests/webhook_event.rs`, through the public API.
#[test]
fn the_summary_is_dropped_when_the_envelope_is_still_too_big() {
    let big = json!({
        "v": 1, "id": "x", "type": "cron_run_finished", "destination": "g", "at": 1,
        "data": {"summary": "s".repeat(20_000), "truncated": false}
    });
    let bytes = fit(big).unwrap();
    assert!(bytes.len() <= MAX_BODY);
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["data"]["summary"], "");
    assert_eq!(v["data"]["truncated"], true);

    let hopeless = json!({"v": 1, "data": {"other": "o".repeat(20_000)}});
    assert_eq!(fit(hopeless), Err(BuildError::TooLarge));
}
