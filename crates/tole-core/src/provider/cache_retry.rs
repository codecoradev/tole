//! Single-retry recovery for detected mid-session full prompt-cache misses (#1474).
//!
//! Provider prompt caches occasionally miss completely (`cached_tokens == 0`)
//! right after a cached step due to cache write-lag (#1472). A single identical
//! retry hits the now-written cache and re-prices the step.

use serde_json::Value;

/// Minimum `prompt_tokens` for a full cache miss to justify a retry.
pub(crate) const MIN_PROMPT_TOKENS: u64 = 4000;

/// Extract cached prompt tokens from a provider `usage` object using the same
/// preference chain as `tole-cli`'s usage report and mission summary.
pub(crate) fn cached_tokens(usage: &Value) -> Option<u64> {
    u64_at(usage, &["prompt_tokens_details", "cached_tokens"])
        .or_else(|| u64_at(usage, &["prompt_tokens_details", "cached_read_tokens"]))
        .or_else(|| u64_at(usage, &["cached_tokens"]))
        .or_else(|| u64_at(usage, &["cache_read_input_tokens"]))
        .or_else(|| u64_at(usage, &["prompt_cache_hit_tokens"]))
}

/// Return `Some((prompt_tokens, prev_cached))` when `usage` represents a full
/// prompt-cache miss (`prompt_tokens >= 4000`, `cached_tokens == 0`) right
/// after a step that had cache hits (`prev_cached > 0`).
pub(crate) fn should_retry(
    usage: Option<&Value>,
    last_step_cached: Option<u64>,
) -> Option<(u64, u64)> {
    let prev_cached = last_step_cached.filter(|&c| c > 0)?;
    let usage = usage?;
    let prompt = usage.get("prompt_tokens").and_then(Value::as_u64)?;
    let cached = cached_tokens(usage)?;
    (prompt >= MIN_PROMPT_TOKENS && cached == 0).then_some((prompt, prev_cached))
}

pub(crate) fn format_log_line(prompt: u64, prev_cached: u64, retried_misses: u64) -> String {
    format!(
        "debug: provider cache-miss retry prompt_tokens={prompt} prev_cached={prev_cached} retried_misses={retried_misses}"
    )
}

fn u64_at(v: &Value, path: &[&str]) -> Option<u64> {
    let mut cur = v;
    for k in path {
        cur = cur.get(k)?;
    }
    cur.as_u64()
}
