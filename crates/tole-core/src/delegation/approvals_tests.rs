//! The strict record parser is private, so its test stays here; the rest of the
//! approvals tests use the public API and live in
//! `tests/delegation_approvals_unit/` (#1249).

use super::*;
use serde_json::{json, Value};

#[test]
fn records_parse_strictly() {
    let ok = Record::Consume {
        req: "dap-1".into(),
        node: "n".into(),
        fingerprint: "f".into(),
        at: 1,
    };
    assert_eq!(Record::parse(&ok.to_line()).unwrap(), Some(ok.clone()));
    let mut v: Value = serde_json::from_str(&ok.to_line()).unwrap();
    v["extra"] = json!(1);
    let e = Record::parse(&v.to_string()).unwrap_err();
    assert!(matches!(e, LedgerError::Corrupt { .. }), "{e}");
    let mut v: Value = serde_json::from_str(&ok.to_line()).unwrap();
    v["kind"] = json!("grant");
    assert_eq!(Record::parse(&v.to_string()).unwrap(), None);
    let mut v: Value = serde_json::from_str(&ok.to_line()).unwrap();
    v["v"] = json!(APPROVALS_VERSION + 1);
    let e = Record::parse(&v.to_string()).unwrap_err();
    assert!(matches!(e, LedgerError::NewerVersion { .. }), "{e}");
    // Unknown fields are refused inside a request too.
    let request = Request {
        req: "dap-a".into(),
        goal: "g".into(),
        node: "n".into(),
        session: "s".into(),
        tool: "write_file".into(),
        risk: Risk::Write,
        origin: Origin::Builtin,
        target: None,
        input: json!({}),
        display: "d".into(),
        truncated: false,
        secrets: false,
        protected: false,
        fingerprint: "f".into(),
        workspace: "/w".into(),
        chain: vec![],
        level_secs: 120,
        expires_at: 2,
        at: 1,
    };
    let mut v: Value = serde_json::to_value(Record::Request(request)).unwrap();
    v["note"] = json!("allow me");
    assert!(Record::parse(&v.to_string()).is_err());
}
