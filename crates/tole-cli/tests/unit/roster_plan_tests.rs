use super::*;

#[test]
fn normalize_plan_validates_enums_and_defaults() {
    let plan = normalize_plan(&serde_json::json!({
        "entries": [
            {"content": "step one", "status": "in_progress"},
            {"content": "step two", "priority": "high"},
        ]
    }))
    .unwrap();
    assert_eq!(
        plan,
        serde_json::json!([
            {"content": "step one", "priority": "medium", "status": "in_progress"},
            {"content": "step two", "priority": "high", "status": "pending"},
        ])
    );
}

#[test]
fn normalize_plan_rejects_malformed_input_loudly() {
    // Missing array.
    assert!(normalize_plan(&serde_json::json!({})).is_err());
    // Empty content.
    assert!(normalize_plan(&serde_json::json!({"entries": [{"content": " "}]})).is_err());
    // Out-of-enum values are refused, not silently coerced — the
    // model sees the error text and self-corrects.
    assert!(normalize_plan(
        &serde_json::json!({"entries": [{"content": "x", "priority": "urgent"}]})
    )
    .is_err());
    assert!(
        normalize_plan(&serde_json::json!({"entries": [{"content": "x", "status": "done"}]}))
            .is_err()
    );
}
