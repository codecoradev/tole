//! Turn-step helpers: the canonical form of a tool input (split from
//! `turn/mod.rs`, re-exported at `turn::`), the rules of a tool-call batch
//! (#1473) and debug-gated per-step step-kind visibility.

use crate::machine::ReplaySafety;
use crate::sandbox::report::{verbose_value, VERBOSE_ENV};
use crate::sanitize::sanitize_one_line;
use crate::tool::{Risk, ToolRegistry};
use serde_json::Value;

/// Canonical JSON string: object keys sorted recursively, so `{a,b}` and
/// `{b,a}` fingerprint identically.
pub(crate) fn canonical_json(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
            keys.sort();
            let parts: Vec<String> = keys
                .iter()
                .map(|k| format!("{:?}:{}", k, canonical_json(&map[*k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", parts.join(","))
        }
        _ => serde_json::to_string(v).unwrap_or_default(),
    }
}

/// Whether every call of a response runs in this step: the first rule (#480,
/// all ReadOnly) or the second (#1473).
pub(super) fn runs_in_full(
    registry: &ToolRegistry,
    first: &str,
    extras: &[(String, Value)],
) -> bool {
    super::is_read_only_batch(registry, first, extras)
        || is_companion_batch(registry, first, extras)
}

/// #1473: a response runs in full when it holds exactly one companion
/// (`Tool::is_batch_companion`, the plan update) and at most one other Write
/// call. Nothing Destructive or unknown rides in it, and every call still
/// passes `gate::authorize` on its own.
pub(super) fn is_companion_batch(
    registry: &ToolRegistry,
    first: &str,
    extras: &[(String, Value)],
) -> bool {
    let (mut companions, mut writes) = (0usize, 0usize);
    for name in std::iter::once(first).chain(extras.iter().map(|(t, _)| t.as_str())) {
        let Some(tool) = registry.get(name) else {
            return false;
        };
        match (tool.risk(), tool.is_batch_companion()) {
            (Risk::Destructive, _) => return false,
            (_, true) => companions += 1,
            (Risk::Write, false) => writes += 1,
            (Risk::ReadOnly, false) => {}
        }
    }
    companions == 1 && writes <= 1
}

/// Replay contract of a call stubbed because an earlier call in its batch
/// failed: `Never` for anything but a read-only tool, so a crash between the
/// stub's `begin` and its settlement can never run what was skipped.
pub(super) fn stub_replay_safety(registry: &ToolRegistry, tool: &str) -> ReplaySafety {
    if registry
        .get(tool)
        .is_some_and(|t| t.risk() != Risk::ReadOnly)
    {
        ReplaySafety::Never
    } else {
        ReplaySafety::Idempotent
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static TEST_LOG: std::cell::RefCell<Option<(bool, Vec<String>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether `env` enables step-kind debug logging (reuses `TOLE_VERBOSE`).
pub(super) fn enabled_in(env: &dyn Fn(&str) -> Option<String>) -> bool {
    env(VERBOSE_ENV).is_some_and(|v| verbose_value(&v))
}

/// Whether step-kind debug logging is enabled for this turn (default off).
pub(super) fn enabled() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_LOG.with(|c| c.borrow().as_ref().map(|(on, _)| *on)) {
        return on;
    }
    enabled_in(&|k| std::env::var(k).ok())
}

/// Format one step-kind debug line:
/// `debug: step {n} tool_calls={k} tools=[a,b] text_only={bool}`.
pub(super) fn format_line(step: usize, tools: &[&str], text_only: bool) -> String {
    let clean: Vec<String> = tools.iter().map(|t| sanitize_one_line(t)).collect();
    format!(
        "debug: step {step} tool_calls={} tools=[{}] text_only={text_only}",
        clean.len(),
        clean.join(",")
    )
}

pub(super) fn log(on: bool, step: usize, tools: &[&str], text_only: bool) {
    if !on {
        return;
    }
    let line = format_line(step, tools, text_only);
    #[cfg(test)]
    if TEST_LOG.with(|c| {
        c.borrow_mut().as_mut().is_some_and(|(_, v)| {
            v.push(line.clone());
            true
        })
    }) {
        return;
    }
    eprintln!("{line}");
}

pub(super) fn log_batch(on: bool, step: usize, batch: &[(String, Value)]) {
    if on {
        let names: Vec<&str> = batch.iter().map(|(t, _)| t.as_str()).collect();
        log(true, step, &names, false);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/turn_step_log_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/unit/turn_step_economy_tests.rs"]
mod economy_tests;
