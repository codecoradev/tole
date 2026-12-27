//! The display text of a tool result for observers (issue #196).

use crate::tool::Tool;
use serde_json::Value;

/// Characters a tool's own [`Tool::result_preview`] may take.
const OWN_PREVIEW_CHARS: usize = 1_000;

/// Bounded display excerpt: the first ~200 chars of a tool output/error.
/// Display only: the durable settlement always carries the full value. `raw`
/// is already redacted (#677): redact first, then cut, so the cut never leaves
/// part of a secret.
pub(super) fn short_preview(raw: &str) -> String {
    cut(raw, 200)
}

/// What a live view shows of a successful `out` (already redacted): the
/// tool's own text, else the start of its JSON.
pub(super) fn result_preview(tool: Option<&dyn Tool>, out: &Value) -> String {
    match tool.and_then(|t| t.result_preview(out)) {
        Some(own) => cut(&own, OWN_PREVIEW_CHARS),
        None => short_preview(&out.to_string()),
    }
}

fn cut(raw: &str, max: usize) -> String {
    let mut out: String = raw.chars().take(max).collect();
    if raw.chars().count() > max {
        out.push('…');
    }
    out
}
