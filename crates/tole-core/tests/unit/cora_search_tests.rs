//! Unit tests of `integrations::cora_search`, moved out of the module unchanged
//! (size guard).

use super::*;

#[test]
fn classified_readonly() {
    let t = CoraSearchTool::new();
    assert_eq!(t.risk(), Risk::ReadOnly);
}

#[test]
fn rejects_empty_query() {
    let t = CoraSearchTool::new();
    let err = t.execute(json!({"query": "   "})).unwrap_err();
    assert!(err.contains("empty"));
}

#[test]
fn rejects_missing_query_field() {
    let t = CoraSearchTool::new();
    assert!(t.execute(json!({"q": "x"})).is_err());
}
