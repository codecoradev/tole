//! #1491: a successful `write_file` records into the session's
//! authored-path ledger; a refused path records nothing. That ledger is
//! what RC-1's self-authored rm exception consults.

use serde_json::json;
use tole_cli::tools::WriteFileTool;
use tole_core::authored::AuthoredLedger;
use tole_core::tool::Tool;

mod common;
use common::TestDir;

#[test]
fn write_file_records_into_the_ledger() {
    let dir = TestDir::new("tole-write-ledger");
    let ledger = AuthoredLedger::new();
    let t = WriteFileTool::new(dir.to_path_buf()).with_authored(Some(ledger.clone()));
    let ok = t.execute(json!({ "path": "gen/out.txt", "content": "x" }));
    assert!(ok.is_ok(), "{ok:?}");
    assert!(ledger.contains(&dir.join("gen").join("out.txt")));
    let escaped = t.execute(json!({ "path": "../outside.txt", "content": "x" }));
    assert!(escaped.is_err());
    assert!(!ledger.contains(&dir.parent().unwrap().join("outside.txt")));
}
