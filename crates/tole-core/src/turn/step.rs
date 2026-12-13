//! Turn-step helpers: the canonical form of a tool input (split from
//! `turn/mod.rs`, re-exported at `turn::`) and debug-gated per-step
//! step-kind visibility (#1473).

use crate::sandbox::report::{verbose_value, VERBOSE_ENV};
use crate::sanitize::sanitize_one_line;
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
