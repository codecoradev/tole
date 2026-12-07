//! The interactive approver's decisions, with a scripted prompt instead of a
//! terminal (moved out of `src/approver.rs` so the crate's source only goes down,
//! #1251).

use serde_json::Value;
use std::sync::{Arc, Mutex};
use tole_cli::approver::{InteractiveApprover, PromptFn};
use tole_core::approval::{Approver, ToolRequest, Verdict};
use tole_core::tool::Risk;

/// Scripted prompt: records requests, replays canned verdicts.
struct ScriptedPrompt {
    answers: Mutex<Vec<Verdict>>,
    seen: Arc<Mutex<Vec<String>>>,
}

impl ScriptedPrompt {
    fn new(answers: Vec<Verdict>) -> Self {
        ScriptedPrompt {
            answers: Mutex::new(answers),
            seen: Arc::default(),
        }
    }
}

impl PromptFn for ScriptedPrompt {
    fn prompt(&self, _req: &ToolRequest<'_>) -> Verdict {
        self.seen.lock().unwrap().push("prompted".into());
        self.answers.lock().unwrap().pop().unwrap_or(Verdict::Deny)
    }
}

fn req(tool: &str, risk: Risk) -> ToolRequest<'_> {
    ToolRequest {
        tool,
        risk,
        input: &Value::Null,
        description: format!("{tool} description"),
        target: None,
        summary: None,
    }
}

#[test]
fn write_prompted_then_allowed_or_denied() {
    for answer in [Verdict::Allow, Verdict::Deny] {
        let a = InteractiveApprover::new(ScriptedPrompt::new(vec![answer]));
        assert_eq!(a.decide(&req("write_file", Risk::Write)), answer);
    }
}

#[test]
fn allow_pattern_skips_prompt_for_write() {
    let a = InteractiveApprover::new(ScriptedPrompt::new(vec![]))
        .with_allow_patterns(vec!["write_*".into()]);
    assert_eq!(a.decide(&req("write_file", Risk::Write)), Verdict::Allow);
}

#[test]
fn destructive_always_prompts_even_with_pattern() {
    let a = InteractiveApprover::new(ScriptedPrompt::new(vec![Verdict::Allow]))
        .with_allow_patterns(vec!["*".into()])
        .with_auto_write(true);
    // Pattern and --yes both set, yet Destructive still prompts —
    // and here the human says Allow.
    assert_eq!(a.decide(&req("rm_rf", Risk::Destructive)), Verdict::Allow);
}

#[test]
fn interactive_marker_is_true() {
    let a = InteractiveApprover::stdio();
    assert!(a.interactive());
}

#[test]
fn auto_write_allows_write_without_prompt() {
    let a = InteractiveApprover::new(ScriptedPrompt::new(vec![])).with_auto_write(true);
    assert_eq!(a.decide(&req("write_file", Risk::Write)), Verdict::Allow);
}

/// Issue #176 PR 2: a pattern appended at runtime (the ACP
/// allow_always grant) auto-allows the NEXT call without prompting.
#[test]
fn runtime_appended_pattern_allows_subsequent_calls() {
    let handle = Arc::new(Mutex::new(Vec::new()));
    let prompt = ScriptedPrompt::new(vec![Verdict::Allow]);
    let seen = Arc::clone(&prompt.seen);
    let a = InteractiveApprover::new(prompt).with_shared_patterns(Arc::clone(&handle));
    // First call prompts (empty store) and the human allows.
    assert_eq!(a.decide(&req("write_file", Risk::Write)), Verdict::Allow);
    // The bridge grants the exact tool name — no new pattern means
    // this fails; the grantor (AcpPrompt) is what appends.
    handle.lock().unwrap().push("write_file".to_string());
    assert_eq!(a.decide(&req("write_file", Risk::Write)), Verdict::Allow);
    assert_eq!(seen.lock().unwrap().len(), 1, "second call must not prompt");
}

/// Issue #176 PR 2: the approval config option flips auto-write
/// mid-session through the shared handle.
#[test]
fn shared_auto_write_flips_mid_session() {
    let handle = Arc::new(Mutex::new(false));
    let a = InteractiveApprover::new(ScriptedPrompt::new(vec![]))
        .with_shared_auto_write(Arc::clone(&handle));
    // ask: prompts, no canned answer → Deny (fail closed).
    assert_eq!(a.decide(&req("write_file", Risk::Write)), Verdict::Deny);
    *handle.lock().unwrap() = true;
    assert_eq!(a.decide(&req("write_file", Risk::Write)), Verdict::Allow);
    // Destructive is unreachable via the flag, per the PRD.
    assert_eq!(a.decide(&req("rm_rf", Risk::Destructive)), Verdict::Deny);
}

/// Destructive ignores runtime-granted patterns: an exact-name grant
/// for a Destructive tool must not skip the prompt.
#[test]
fn runtime_pattern_cannot_reach_destructive() {
    let handle = Arc::new(Mutex::new(vec!["rm_rf".to_string()]));
    let a = InteractiveApprover::new(ScriptedPrompt::new(vec![])).with_shared_patterns(handle);
    assert_eq!(a.decide(&req("rm_rf", Risk::Destructive)), Verdict::Deny);
}
