//! `TOLE_SCRATCH` reaches `run_command` children (#1491): set once the turn
//! loop has named the session, never inherited from a parent, and the
//! directory goes when the registry does.
#![cfg(all(unix, feature = "shell-tools"))]

#[path = "support/test_dir.rs"]
mod test_dir;

use serde_json::json;
use std::sync::OnceLock;
use test_dir::TestDir;
use tole_core::approval::AllowlistApprover;
use tole_core::run_command::RunCommandTool;
use tole_core::secrets::SecretSet;
use tole_core::tool::{Tool, ToolRegistry};

/// One data dir for the whole binary: the default scratch root reads
/// `CODECORA_HOME`, and this process sets it exactly once.
fn home() -> &'static std::path::Path {
    static HOME: OnceLock<TestDir> = OnceLock::new();
    HOME.get_or_init(|| {
        let d = TestDir::new("scr-env-home");
        std::env::set_var("CODECORA_HOME", &*d);
        std::env::set_var("TOLE_SCRATCH", "/inherited/from/the/parent");
        d
    })
}

fn registry(cwd: &std::path::Path) -> ToolRegistry {
    let mut reg = ToolRegistry::with_approver(AllowlistApprover::allow_only(vec![]));
    reg.register(Box::new(RunCommandTool::new(cwd.to_path_buf())))
        .unwrap();
    reg
}

fn printenv(reg: &ToolRegistry) -> String {
    let out = reg
        .get("run_command")
        .unwrap()
        .execute(json!({"command": "printenv TOLE_SCRATCH"}))
        .unwrap();
    out["stdout"].as_str().unwrap().trim().to_owned()
}

#[test]
fn the_child_gets_its_sessions_directory_and_it_is_removed_with_the_registry() {
    let home = home();
    let ws = TestDir::new("scr-env-ws");
    let reg = registry(&ws);
    reg.sync_history("s-env-1", &[], &SecretSet::default());
    let got = std::path::PathBuf::from(printenv(&reg));
    assert!(got.is_dir(), "{got:?}");
    assert!(got.starts_with(home.canonicalize().unwrap().join("tole/scratch")));
    assert!(got.ends_with("s-env-1"));
    assert!(!got.starts_with(&*ws), "outside every workspace");
    drop(reg);
    assert!(!got.exists());
}

#[test]
fn no_session_no_variable_and_a_parents_value_never_leaks() {
    home();
    let ws = TestDir::new("scr-env-nosess");
    let reg = registry(&ws);
    // The turn loop has not named the session: the inherited value is dropped, none is set.
    let out = reg
        .get("run_command")
        .unwrap()
        .execute(json!({"command": "printenv TOLE_SCRATCH"}))
        .unwrap();
    assert_eq!(out["stdout"], "");
    assert_ne!(out["status"], 0);
}

#[test]
fn the_tool_text_names_the_variable() {
    let s = RunCommandTool::new("/".into()).summary();
    assert!(s.contains("TOLE_SCRATCH"), "{s}");
}
