//! Usage report derived from the durable usage ledger (issue #211).
//!
//! A pure fold over `UsageRecord`s: shared by `tole status`, the serve
//! status JSON, the session-status tool and the mission `fact/mission`
//! register, so every face reports the same numbers. Read-time only —
//! nothing here writes or changes any budget decision.
//!
//! Tolerant by construction: older sessions have no `tole_wire`, some
//! gateways report no cached tokens, mocks report nothing. Unknown is
//! modelled as `None`/`*_known: false` and rendered `n/a`, never as a
//! measured zero.

use serde_json::{json, Value};
use tole_core::entry::Entry;
use tole_core::storage::UsageRecord;

/// One step's request-size split, in characters (see
/// `tole_core::openai::WireStats`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WirePoint {
    /// `system_chars + tools_chars`: the stable prefix of the request.
    pub prefix_chars: u64,
    pub system_chars: u64,
    pub tools_chars: u64,
    pub history_chars: u64,
    /// Message count of the request; `None` when the record does not carry it
    /// (unknown is never rendered as a measured zero).
    pub messages: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageReport {
    /// Provider steps with reported usage (`provider_steps`, same as the mission
    /// step budget counts).
    pub steps: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// `completion_tokens_details.reasoning_tokens`; 0 with
    /// `reasoning_known: false` when no step reported it.
    pub reasoning_tokens: u64,
    pub reasoning_known: bool,
    /// Cached prompt tokens; 0 with `cached_known: false` when no step
    /// reported them.
    pub cached_tokens: u64,
    pub cached_known: bool,
    /// cached / prompt over the steps that reported cached tokens; None
    /// when unknown or when those steps' prompt total is 0.
    pub cache_hit_rate: Option<f64>,
    /// First / last ledger step carrying `tole_wire` (None for sessions
    /// recorded before it existed).
    pub wire_first: Option<WirePoint>,
    pub wire_last: Option<WirePoint>,
    /// History growth in characters per step between `wire_first` and
    /// `wire_last` (None unless they are different steps).
    pub history_growth_per_step: Option<f64>,
}

// The provider-step rule lives with the code that writes the usage rows.
pub use tole_core::transcript::{provider_steps, reports_provider_usage};

fn u64_at(v: &Value, path: &[&str]) -> Option<u64> {
    let mut cur = v;
    for k in path {
        cur = cur.get(k)?;
    }
    cur.as_u64()
}

/// Cached prompt tokens of one step. Preference order: the OpenAI
/// `prompt_tokens_details.cached_tokens`, then the gateway variant
/// `prompt_tokens_details.cached_read_tokens` (both seen in
/// evals/traces/glm), then top-level `cached_tokens`, Anthropic-style
/// `cache_read_input_tokens` and DeepSeek-style `prompt_cache_hit_tokens`.
fn cached_of(u: &Value) -> Option<u64> {
    u64_at(u, &["prompt_tokens_details", "cached_tokens"])
        .or_else(|| u64_at(u, &["prompt_tokens_details", "cached_read_tokens"]))
        .or_else(|| u64_at(u, &["cached_tokens"]))
        .or_else(|| u64_at(u, &["cache_read_input_tokens"]))
        .or_else(|| u64_at(u, &["prompt_cache_hit_tokens"]))
}

fn wire_of(u: &Value) -> Option<WirePoint> {
    let w = u.get(tole_core::transcript::WIRE_KEY)?;
    let system_chars = w.get("system_chars")?.as_u64()?;
    let tools_chars = w.get("tools_chars")?.as_u64()?;
    let history_chars = w.get("history_chars")?.as_u64()?;
    Some(WirePoint {
        prefix_chars: system_chars.saturating_add(tools_chars),
        system_chars,
        tools_chars,
        history_chars,
        messages: w.get("messages").and_then(Value::as_u64),
    })
}

/// Fold a session's usage ledger into a report. Never panics; missing or
/// malformed fields are treated as unknown.
pub fn usage_report(usages: &[UsageRecord]) -> UsageReport {
    let mut r = UsageReport {
        steps: provider_steps(usages),
        prompt_tokens: 0,
        completion_tokens: 0,
        reasoning_tokens: 0,
        reasoning_known: false,
        cached_tokens: 0,
        cached_known: false,
        cache_hit_rate: None,
        wire_first: None,
        wire_last: None,
        history_growth_per_step: None,
    };
    // Prompt tokens of the steps that reported cached tokens (rate
    // denominator: a step with no cache info must not dilute the rate).
    let mut prompt_of_cached_steps: u64 = 0;
    let mut first_idx: Option<usize> = None;
    let mut last_idx: Option<usize> = None;
    for (i, rec) in usages.iter().enumerate() {
        let u = &rec.usage;
        let prompt = u64_at(u, &["prompt_tokens"]).unwrap_or(0);
        r.prompt_tokens = r.prompt_tokens.saturating_add(prompt);
        r.completion_tokens = r
            .completion_tokens
            .saturating_add(u64_at(u, &["completion_tokens"]).unwrap_or(0));
        if let Some(x) = u64_at(u, &["completion_tokens_details", "reasoning_tokens"]) {
            r.reasoning_known = true;
            r.reasoning_tokens = r.reasoning_tokens.saturating_add(x);
        }
        if let Some(c) = cached_of(u) {
            r.cached_known = true;
            r.cached_tokens = r.cached_tokens.saturating_add(c);
            prompt_of_cached_steps = prompt_of_cached_steps.saturating_add(prompt);
        }
        if let Some(w) = wire_of(u) {
            if r.wire_first.is_none() {
                r.wire_first = Some(w);
                first_idx = Some(i);
            }
            r.wire_last = Some(w);
            last_idx = Some(i);
        }
    }
    if r.cached_known && prompt_of_cached_steps > 0 {
        r.cache_hit_rate = Some(r.cached_tokens as f64 / prompt_of_cached_steps as f64);
    }
    if let (Some(f), Some(l), Some(fi), Some(li)) = (r.wire_first, r.wire_last, first_idx, last_idx)
    {
        if li > fi {
            r.history_growth_per_step =
                Some((l.history_chars as f64 - f.history_chars as f64) / (li - fi) as f64);
        }
    }
    r
}

/// Cache-write (creation) tokens of one step: Anthropic-style
/// `cache_creation_input_tokens`, or the gateway variant
/// `prompt_tokens_details.cache_write_tokens`.
fn cache_write_of(u: &Value) -> Option<u64> {
    u64_at(u, &["cache_creation_input_tokens"])
        .or_else(|| u64_at(u, &["prompt_tokens_details", "cache_write_tokens"]))
}

/// Provider-reported token stats of one user turn (#379): the sum over the
/// provider steps of the turn. Derived at read time from the durable usage
/// ledger, so there is no second copy to drift and sessions recorded
/// before this existed read the same way.
///
/// Every field is `None` until at least one step reported it: unknown is
/// never coerced to 0. No elapsed time is carried — it is not measured, so
/// it is not shown.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnStats {
    /// 1-based position of the turn in the session.
    pub turn: u64,
    /// Id of the user message that opened the turn.
    pub user_entry: String,
    /// Provider steps of the turn that reported usage.
    pub steps: u64,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    /// Sum of the ledger rows that carry a cost; `None` when none does.
    pub cost_usd: Option<f64>,
}

fn add(acc: &mut Option<u64>, x: Option<u64>) {
    if let Some(x) = x {
        *acc = Some(acc.unwrap_or(0).saturating_add(x));
    }
}

/// Fold the usage ledger into per-user-turn stats. A usage row belongs to
/// the turn that was open at the entry it is attached to. Never panics;
/// rows attached to unknown entries (or before the first user message) are
/// ignored rather than guessed into a turn.
pub fn turn_stats(entries: &[Entry], usages: &[UsageRecord]) -> Vec<TurnStats> {
    let starts = tole_core::transcript::turn_starts(entries);
    let mut out: Vec<TurnStats> = starts
        .iter()
        .enumerate()
        .map(|(n, &i)| TurnStats {
            turn: n as u64 + 1,
            user_entry: entries[i].id.clone(),
            steps: 0,
            input_tokens: None,
            output_tokens: None,
            cache_read_tokens: None,
            cache_write_tokens: None,
            reasoning_tokens: None,
            cost_usd: None,
        })
        .collect();
    let index: std::collections::HashMap<&str, usize> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    for rec in usages {
        let Some(&at) = index.get(rec.entry_id.as_str()) else {
            continue;
        };
        let open = starts.partition_point(|&s| s <= at);
        let Some(t) = open.checked_sub(1).and_then(|k| out.get_mut(k)) else {
            continue;
        };
        if let Some(c) = rec.cost_usd {
            t.cost_usd = Some(t.cost_usd.unwrap_or(0.0) + c);
        }
        if !reports_provider_usage(rec) {
            continue;
        }
        let u = &rec.usage;
        t.steps += 1;
        add(&mut t.input_tokens, u64_at(u, &["prompt_tokens"]));
        add(&mut t.output_tokens, u64_at(u, &["completion_tokens"]));
        add(&mut t.cache_read_tokens, cached_of(u));
        add(&mut t.cache_write_tokens, cache_write_of(u));
        add(
            &mut t.reasoning_tokens,
            u64_at(u, &["completion_tokens_details", "reasoning_tokens"]),
        );
    }
    out
}

/// The `usage_report` status object plus the additive per-turn array.
pub fn usage_json(entries: &[Entry], usages: &[UsageRecord]) -> Value {
    let mut j = usage_report(usages).to_json();
    j["turns"] = Value::Array(
        turn_stats(entries, usages)
            .iter()
            .map(TurnStats::to_json)
            .collect(),
    );
    j
}

impl TurnStats {
    /// Unknown values are `null` (never a fabricated zero).
    pub fn to_json(&self) -> Value {
        json!({
            "turn": self.turn,
            "user_entry": self.user_entry,
            "steps": self.steps,
            "input_tokens": self.input_tokens,
            "output_tokens": self.output_tokens,
            "cache_read_tokens": self.cache_read_tokens,
            "cache_write_tokens": self.cache_write_tokens,
            "reasoning_tokens": self.reasoning_tokens,
            "cost_usd": self.cost_usd,
        })
    }

    /// One human line; unknown reads `n/a`.
    pub fn render_line(&self) -> String {
        let n = |v: Option<u64>| v.map_or("n/a".to_string(), |x| x.to_string());
        format!(
            "turn {}: {} steps, {} in / {} out / {} cache read / {} cache write / {} reasoning",
            self.turn,
            self.steps,
            n(self.input_tokens),
            n(self.output_tokens),
            n(self.cache_read_tokens),
            n(self.cache_write_tokens),
            n(self.reasoning_tokens),
        )
    }
}

/// Per-turn lines for `tole status` (empty when the session has no turn).
pub fn turn_lines(entries: &[Entry], usages: &[UsageRecord]) -> Vec<String> {
    let turns = turn_stats(entries, usages);
    if turns.is_empty() {
        return Vec::new();
    }
    let mut lines = vec!["per turn:".to_string()];
    lines.extend(turns.iter().map(|t| format!("  {}", t.render_line())));
    lines
}

fn wire_json(w: &WirePoint) -> Value {
    json!({
        "prefix_chars": w.prefix_chars,
        "system_chars": w.system_chars,
        "tools_chars": w.tools_chars,
        "history_chars": w.history_chars,
        "messages": w.messages,
    })
}

impl UsageReport {
    /// The additive JSON object served by the status faces. Unknown
    /// values are `null` (never a fabricated zero).
    pub fn to_json(&self) -> Value {
        let wire = match (&self.wire_first, &self.wire_last) {
            (Some(f), Some(l)) => json!({
                "first": wire_json(f),
                "last": wire_json(l),
                "history_growth_per_step": self.history_growth_per_step,
            }),
            _ => Value::Null,
        };
        json!({
            "steps": self.steps,
            "prompt_tokens": self.prompt_tokens,
            "completion_tokens": self.completion_tokens,
            "reasoning_tokens": if self.reasoning_known { json!(self.reasoning_tokens) } else { Value::Null },
            "cached_tokens": if self.cached_known { json!(self.cached_tokens) } else { Value::Null },
            "cache_hit_rate": self.cache_hit_rate,
            "wire": wire,
        })
    }

    /// Human lines for `tole status`, rendered AFTER the pre-existing
    /// lines. Unknown values read `n/a`.
    pub fn render_lines(&self) -> Vec<String> {
        let reasoning = if self.reasoning_known {
            self.reasoning_tokens.to_string()
        } else {
            "n/a".to_string()
        };
        let cached = if self.cached_known {
            self.cached_tokens.to_string()
        } else {
            "n/a".to_string()
        };
        let rate = match self.cache_hit_rate {
            Some(x) => format!("{:.1}%", x * 100.0),
            None => "n/a".to_string(),
        };
        let mut lines = vec![
            format!("steps:   {}", self.steps),
            format!(
                "tokens:  {} prompt / {} completion / {reasoning} reasoning / {cached} cached (hit rate {rate})",
                self.prompt_tokens, self.completion_tokens
            ),
        ];
        match (&self.wire_first, &self.wire_last) {
            (Some(f), Some(l)) => {
                let point = |w: &WirePoint| {
                    format!(
                        "{} prefix (system+tools) + {} history chars",
                        w.prefix_chars, w.history_chars
                    )
                };
                lines.push(format!("wire:    first step: {}", point(f)));
                lines.push(format!("         last step:  {}", point(l)));
                lines.push(match self.history_growth_per_step {
                    Some(g) => format!("         history growth: {g:+.1} chars/step"),
                    None => "         history growth: n/a".to_string(),
                });
            }
            _ => lines.push("wire:    n/a (no per-step request size recorded)".to_string()),
        }
        lines
    }
}

#[cfg(test)]
#[path = "../../tests/unit/session_usage_tests.rs"]
mod tests;
