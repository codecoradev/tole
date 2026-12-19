//! #1473 Deliverable 1: debug-gated per-step step-kind visibility in `drive`.

use super::super::*;
use super::{enabled_in, format_line, TEST_LOG};
use crate::entry::Entry;
use crate::provider::{Provider, ProviderError, ProviderOutput};
use crate::sandbox::report::VERBOSE_ENV;
use crate::storage::JsonlStorage;
use crate::test_dir::TestDir;
use crate::tool::{Risk, Tool, ToolRegistry};
use serde_json::{json, Value};
use std::collections::VecDeque;

struct StepLogGuard;
impl StepLogGuard {
    fn new(on: bool) -> Self {
        TEST_LOG.with(|c| *c.borrow_mut() = Some((on, Vec::new())));
        Self
    }
    fn take(&self) -> Vec<String> {
        TEST_LOG.with(|c| {
            c.borrow_mut()
                .as_mut()
                .map(|(_, v)| std::mem::take(v))
                .unwrap_or_default()
        })
    }
}
impl Drop for StepLogGuard {
    fn drop(&mut self) {
        TEST_LOG.with(|c| *c.borrow_mut() = None);
    }
}

struct ReadTool(&'static str);
impl Tool for ReadTool {
    fn name(&self) -> &str {
        self.0
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        Ok(input)
    }
}

struct Scripted {
    script: VecDeque<(ProviderOutput, Vec<(String, Value)>)>,
    extras: Vec<(String, Value)>,
}
impl Scripted {
    fn new(script: Vec<(ProviderOutput, Vec<(String, Value)>)>) -> Self {
        Self {
            script: script.into(),
            extras: Vec::new(),
        }
    }
}
impl Provider for Scripted {
    fn complete(&mut self, _t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        let (out, extras) = self
            .script
            .pop_front()
            .ok_or_else(|| ProviderError("script exhausted".into()))?;
        self.extras = extras;
        Ok(out)
    }
    fn last_extra_tool_calls(&self) -> Vec<(String, Value)> {
        self.extras.clone()
    }
}

#[test]
fn step_log_env_switch_reuses_tole_verbose() {
    let env = |v: Option<&'static str>| {
        move |k: &str| (k == VERBOSE_ENV).then_some(v).flatten().map(String::from)
    };
    assert!(!enabled_in(&env(None)));
    assert!(!enabled_in(&env(Some(""))));
    assert!(!enabled_in(&env(Some("0"))));
    assert!(!enabled_in(&env(Some("false"))));
    assert!(enabled_in(&env(Some("1"))));
    assert!(enabled_in(&env(Some("true"))));
    assert!(enabled_in(&env(Some(" yes "))));
}

#[test]
fn step_log_is_silent_when_off_and_emits_exact_step_kind_when_on() {
    let script = || {
        vec![
            (
                ProviderOutput::ToolCall {
                    tool: "read_file".into(),
                    input: json!({ "path": "a.rs" }),
                },
                vec![("list_dir".into(), json!({ "path": "." }))],
            ),
            (
                ProviderOutput::ToolCall {
                    tool: "read_file".into(),
                    input: json!({ "path": "b.rs" }),
                },
                vec![],
            ),
            (
                ProviderOutput::InvalidToolArgs {
                    tool: "read_file".into(),
                    raw: "{bad".into(),
                    reason: "eof".into(),
                },
                vec![],
            ),
            (
                ProviderOutput::Final {
                    text: "All done.".into(),
                },
                vec![],
            ),
        ]
    };

    for (on, expected) in [
        (false, vec![]),
        (
            true,
            vec![
                "debug: step 1 tool_calls=2 tools=[read_file,list_dir] text_only=false",
                "debug: step 2 tool_calls=1 tools=[read_file] text_only=false",
                "debug: step 3 tool_calls=1 tools=[read_file] text_only=false",
                "debug: step 4 tool_calls=0 tools=[] text_only=true",
            ],
        ),
    ] {
        let guard = StepLogGuard::new(on);
        let dir = TestDir::new(&format!("tole-step-log-{on}"));
        let mut s = JsonlStorage::create(&dir, "log", None).unwrap();
        let mut reg = ToolRegistry::new();
        reg.register(Box::new(ReadTool("read_file"))).unwrap();
        reg.register(Box::new(ReadTool("list_dir"))).unwrap();
        let mut p = Scripted::new(script());
        assert!(matches!(
            run_turn(&mut s, &mut p, &reg, "go").unwrap(),
            TurnOutcome::Final { .. }
        ));
        assert_eq!(guard.take(), expected);
    }

    assert_eq!(
        format_line(1, &["bad\nname"], false),
        "debug: step 1 tool_calls=1 tools=[bad\\u{a}name] text_only=false"
    );
}
