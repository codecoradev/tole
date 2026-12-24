//! #1539: the loop guard counts CONSECUTIVE calls with the same tool AND the
//! same input. An edit, compile, edit cycle never trips it, even when every
//! edit is the same text; the same refused edit sent three times in a row does.

#[path = "support/test_dir.rs"]
mod test_dir;
use serde_json::{json, Value};
use test_dir::TestDir;
use tole_core::approval::AllowlistApprover;
use tole_core::entry::Entry;
use tole_core::file_tools::EditFileTool;
use tole_core::provider::{Provider, ProviderError, ProviderOutput};
use tole_core::storage::{JsonlStorage, Storage};
use tole_core::tool::{Risk, Tool, ToolRegistry};
use tole_core::turn::{run_turn, TurnOutcome, LOOP_TRIP_AFTER};

/// Stands in for the compiler call between two edits.
struct Check;
impl Tool for Check {
    fn name(&self) -> &str {
        "check"
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn execute(&self, _: Value) -> Result<Value, String> {
        Ok(json!("error[E0308]"))
    }
}

/// Serves the same stale `edit_file` call, with a check after each if asked.
struct Script {
    n: usize,
    with_checks: bool,
}
impl Provider for Script {
    fn complete(&mut self, _: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        self.n += 1;
        if self.n > 20 {
            return Ok(ProviderOutput::Final { text: "ok".into() });
        }
        let (tool, input) = if self.with_checks && self.n.is_multiple_of(2) {
            ("check", json!({}))
        } else {
            let stale = json!({"path": "a.rs", "old_hash": "0000000000000000",
                               "old_text": "x", "new_text": "y"});
            ("edit_file", stale)
        };
        Ok(ProviderOutput::ToolCall {
            tool: tool.into(),
            input,
        })
    }
}

fn run(tag: &str, with_checks: bool) -> (TurnOutcome, usize) {
    let dir = TestDir::new(&format!("tole-loop-edit-{tag}"));
    std::fs::write(dir.join("a.rs"), "x").unwrap();
    let mut s = JsonlStorage::create(&dir, "s", None).unwrap();
    let approver = AllowlistApprover::allow_only(vec!["edit_file".into()]);
    let mut reg = ToolRegistry::with_approver(approver);
    reg.register(Box::new(EditFileTool::new(dir.to_path_buf())))
        .unwrap();
    reg.register(Box::new(Check)).unwrap();
    let mut p = Script { n: 0, with_checks };
    let out = run_turn(&mut s, &mut p, &reg, "fix it").unwrap();
    let edits = s
        .entries()
        .iter()
        .filter(|e| e.payload["tool"] == json!("edit_file"))
        .count();
    (out, edits)
}

#[test]
fn an_edit_compile_edit_cycle_never_trips_the_guard() {
    let (out, edits) = run("cycle", true);
    assert!(matches!(out, TurnOutcome::Final { .. }), "{out:?}");
    assert_eq!(
        edits, 10,
        "the same edit ran ten times, never twice in a row"
    );
}

#[test]
fn the_same_refused_edit_three_times_in_a_row_trips_it() {
    let (out, edits) = run("repeat", false);
    assert!(
        matches!(&out, TurnOutcome::LoopDetected { tool, count } if tool == "edit_file" && *count == LOOP_TRIP_AFTER),
        "{out:?}"
    );
    assert_eq!(edits, LOOP_TRIP_AFTER - 1, "the third call is not executed");
}
