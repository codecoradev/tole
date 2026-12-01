//! The per-turn step cap a host clamps (#1239, AC3): `clamp_turn_steps` ends
//! the turn at the clamp, the durable `budget exhausted` record names it, and
//! the default cap is back once the guard drops.

#[path = "support/test_dir.rs"]
mod test_dir;
use serde_json::{json, Value};
use std::cell::Cell;
use test_dir::TestDir;
use tole_core::entry::Entry;
use tole_core::provider::{Provider, ProviderError, ProviderOutput};
use tole_core::storage::{JsonlStorage, Storage};
use tole_core::tool::{Risk, Tool, ToolRegistry};
use tole_core::turn::{clamp_turn_steps, run_turn, TurnOutcome, MAX_STEPS};

struct EchoTool;
impl Tool for EchoTool {
    fn name(&self) -> &str {
        "echo"
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        Ok(input)
    }
}

/// A distinct `echo` call per step, so the loop guard never fires and only
/// the step cap can end the turn.
struct Varying {
    step: Cell<usize>,
}

impl Provider for Varying {
    fn complete(&mut self, _t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        self.step.set(self.step.get() + 1);
        Ok(ProviderOutput::ToolCall {
            tool: "echo".into(),
            input: json!({ "n": self.step.get() }),
        })
    }
}

fn intents(s: &JsonlStorage) -> usize {
    s.entries()
        .iter()
        .filter(|e| e.kind.as_str() == "intent")
        .count()
}

/// The `detail` of the last error entry.
fn last_detail(s: &JsonlStorage) -> Option<Value> {
    s.entries()
        .iter()
        .rev()
        .find(|e| e.kind.as_str() == "error")
        .map(|e| e.payload["detail"].clone())
}

#[test]
fn a_clamped_turn_ends_at_the_cap_and_names_it_durably() {
    let dir = TestDir::new("cora-e3-clamp");
    let mut s = JsonlStorage::create(&dir, "clamp", None).unwrap();
    let mut p = Varying { step: Cell::new(0) };
    let mut reg = ToolRegistry::new();
    reg.register(Box::new(EchoTool)).unwrap();

    // The host clamps this thread's turn to 3 steps: the turn ends there
    // (pc=Final, like any budget exhaustion) and the durable record names
    // the cap in force, not MAX_STEPS.
    {
        let _guard = clamp_turn_steps(3);
        let out = run_turn(&mut s, &mut p, &reg, "hi").unwrap();
        assert!(matches!(out, TurnOutcome::BudgetExhausted));
        assert_eq!(s.state().pc, tole_core::state::Pc::Final);
    }
    assert_eq!(intents(&s), 3);
    assert_eq!(last_detail(&s), Some(json!("3 steps")));

    // The guard is gone: the next turn on the same session runs at the
    // default cap again.
    let out = run_turn(&mut s, &mut p, &reg, "again").unwrap();
    assert!(matches!(out, TurnOutcome::BudgetExhausted));
    assert_eq!(intents(&s), 3 + MAX_STEPS);
    assert_eq!(last_detail(&s), Some(json!(format!("{MAX_STEPS} steps"))));
}
