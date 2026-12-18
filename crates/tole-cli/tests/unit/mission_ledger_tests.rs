use super::{steps_used, tokens_used, BudgetTier};
use serde_json::{json, Value};
use tole_core::entry::Entry;
use tole_core::provider::{Provider, ProviderError, ProviderOutput};
use tole_core::storage::{JsonlStorage, Storage};
use tole_core::tool::ToolRegistry;
use tole_core::turn::run_turn;

/// Reports request sizes (#211) and, optionally, provider usage.
struct Wired {
    usage: Option<Value>,
}
impl Provider for Wired {
    fn complete(&mut self, _t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        Ok(ProviderOutput::Final { text: "ok".into() })
    }
    fn last_usage(&self) -> Option<Value> {
        self.usage.clone()
    }
    fn last_wire_stats(&self) -> Option<Value> {
        Some(json!({"system_chars": 1, "tools_chars": 2, "history_chars": 3, "messages": 1}))
    }
}

fn store(tag: &str) -> JsonlStorage {
    let d = crate::test_dir::TestDir::new(&format!("tole-budget-{tag}"));
    JsonlStorage::create(&d, "b", None).unwrap()
}

/// #211 invariant: a gateway that reports NO usage leaves wire-only
/// ledger rows, which must not count as steps or tokens — the step
/// and token budgets behave exactly as before.
#[test]
fn wire_only_rows_do_not_move_step_or_token_budgets() {
    let mut s = store("wire-only");
    let reg = ToolRegistry::new();
    let mut p = Wired { usage: None };
    for t in ["a", "b", "c"] {
        run_turn(&mut s, &mut p, &reg, t).unwrap();
    }
    assert_eq!(s.usages().len(), 3, "rows are stored (PR 2 needs them)");
    assert_eq!(steps_used(&s), 0);
    assert_eq!(tokens_used(&s), 0);
}

/// Mixed ledger: only rows with provider usage are steps.
#[test]
fn mixed_ledger_counts_only_provider_usage_steps() {
    let mut s = store("mixed");
    let reg = ToolRegistry::new();
    run_turn(&mut s, &mut Wired { usage: None }, &reg, "a").unwrap();
    let mut with = Wired {
        usage: Some(json!({"prompt_tokens": 10, "completion_tokens": 4})),
    };
    run_turn(&mut s, &mut with, &reg, "b").unwrap();
    run_turn(&mut s, &mut Wired { usage: None }, &reg, "c").unwrap();
    run_turn(&mut s, &mut with, &reg, "d").unwrap();
    assert_eq!(s.usages().len(), 4);
    assert_eq!(steps_used(&s), 2);
    assert_eq!(tokens_used(&s), 28);
}

/// Issue #201: explicit flags win per-field; the tier only fills where
/// the operator gave nothing. Issue #1226 pins the default itself.
#[test]
fn tier_resolution_explicit_wins_and_default_fills() {
    let d = BudgetTier::resolve(false, None, None, None);
    assert_eq!(
        (d.max_steps, d.max_minutes, d.max_tokens),
        (160, 60, 4_000_000)
    );
    // `--trust internal` must never fall below the default.
    let t = BudgetTier::resolve(true, None, None, None);
    assert_eq!(
        (t.max_steps, t.max_minutes, t.max_tokens),
        (160, 60, 4_000_000)
    );
    // Explicit values override BOTH tiers, per-field.
    let mixed = BudgetTier::resolve(true, Some(10), None, Some(1_000));
    assert_eq!(
        (mixed.max_steps, mixed.max_minutes, mixed.max_tokens),
        (10, 60, 1_000)
    );
}
