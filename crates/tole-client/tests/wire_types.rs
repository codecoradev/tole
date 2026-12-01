//! Wire types of the client: an approval row decodes its summary and a decision
//! body carries only the keys the server takes (moved out of `src/types.rs` so
//! the file only goes down, #1251).

use serde_json::json;
use tole_client::{Approval, Decision, DecisionRequest};

#[test]
fn an_approval_row_decodes_its_summary_and_keeps_an_unknown_code() {
    let row = json!({
        "id": "apr-1", "tool": "write_file", "status": "pending",
        "summary": {
            "kind": "from_a_newer_server", "target": "n.md", "effect": "adds",
            "insideWorkspace": true, "targetTruncated": false,
            "preview": ["+ hi"], "previewTruncated": false
        }
    });
    let a: Approval = serde_json::from_value(row.clone()).unwrap();
    let s = a.summary.as_ref().expect("a summary");
    assert_eq!(
        (s.kind.as_str(), s.target.as_str()),
        ("from_a_newer_server", "n.md")
    );
    assert!(s.inside_workspace && !s.target_truncated && !s.preview_truncated);
    assert_eq!(s.preview, vec!["+ hi".to_string()]);
    // The summary is a typed field now, not part of `extra`, and the row
    // serializes back to the JSON the server sent.
    assert!(a.extra.is_empty(), "{:?}", a.extra);
    assert_eq!(serde_json::to_value(&a).unwrap(), row);
}

#[test]
fn an_approval_row_without_a_summary_has_none_and_no_key() {
    let row = json!({"id": "apr-1", "tool": "write_file", "status": "pending"});
    let a: Approval = serde_json::from_value(row.clone()).unwrap();
    assert!(a.summary.is_none());
    assert_eq!(serde_json::to_value(&a).unwrap(), row);
}

#[test]
fn a_decision_body_carries_confirm_and_fingerprint_only_for_delegated_rows() {
    let body = |id, d, f| serde_json::to_value(DecisionRequest::new(id, d, f)).unwrap();
    // Serve's own queue: the verdict only (an unknown key would be noise).
    assert_eq!(
        body("apr-1", Decision::Allow, Some("fp")),
        json!({"decision": "allow"})
    );
    // A delegated child: the exact keys serve_delegation::decide_route takes.
    assert_eq!(
        body("dap-9", Decision::Allow, Some("fp")),
        json!({"decision": "allow", "confirm": "dap-9", "fingerprint": "fp"})
    );
    assert_eq!(
        body("dap-9", Decision::Allow, None),
        json!({"decision": "allow", "confirm": "dap-9"})
    );
    assert_eq!(
        body("dap-9", Decision::Deny, None),
        json!({"decision": "deny"})
    );
}
