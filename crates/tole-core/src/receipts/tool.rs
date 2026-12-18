//! `verify_quote` (#1046): a receipt for one claimed quote. It runs the
//! session's own `web_fetch` tool (every lane: the vetting of the URL, the
//! SSRF guard, robots.txt, the size caps and the secret refusal are that
//! tool's, no second fetch path) and gives the text to [`match_quote`].

use super::{match_quote, Support};
use crate::secrets::SecretSet;
use crate::tool::{Risk, Tool};
use serde_json::{json, Value};

/// The `verify_quote` tool, wrapping a `web_fetch` tool of any lane.
pub struct VerifyQuoteTool {
    fetch: Box<dyn Tool>,
    secrets: SecretSet,
    now: fn() -> u64,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `2026-12-18T09:30:00Z`.
fn rfc3339(secs: u64) -> String {
    let (y, m, d) = crate::cron::civil_from_days((secs / 86_400) as i64);
    let s = secs % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

impl VerifyQuoteTool {
    /// `fetch` must be the registered `web_fetch` tool of the session's lane.
    pub fn new(fetch: Box<dyn Tool>) -> Self {
        Self {
            fetch,
            secrets: SecretSet::default(),
            now: unix_now,
        }
    }

    /// Redact the page text and the quote with these secrets before matching,
    /// so a matched quote never holds a known secret.
    pub fn with_secrets(mut self, secrets: &SecretSet) -> Self {
        self.secrets = secrets.clone();
        self
    }

    /// A fixed clock (Unix seconds), for tests.
    pub fn with_clock(mut self, now: fn() -> u64) -> Self {
        self.now = now;
        self
    }
}

impl Tool for VerifyQuoteTool {
    fn name(&self) -> &str {
        "verify_quote"
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn summary(&self) -> String {
        "Check that a page really says a quote: fetches the URL and matches the quote against its \
         text with no model involved. Returns supported (full, partial or none), matched_quote \
         (the page's own words), url and fetched_at. Cite a claim as [matched_quote | url]."
            .into()
    }
    fn describe(&self, input: &Value) -> String {
        format!(
            "verify a quote against {}",
            input["url"].as_str().unwrap_or("?")
        )
    }
    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "quote": {"type": "string",
                    "description": "the exact words claimed (at least 4 words)"},
                "url": {"type": "string", "description": "http(s) URL of the source"}
            },
            "required": ["quote", "url"]
        }))
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        let arg = |k: &str| input[k].as_str().map(str::trim).filter(|s| !s.is_empty());
        let quote = arg("quote").ok_or("verify_quote: 'quote' is required")?;
        let url = arg("url").ok_or("verify_quote: 'url' is required")?;
        let fetched_at = rfc3339((self.now)());
        let page = match self.fetch.execute(json!({"url": url, "format": "text"})) {
            Ok(p) => p,
            Err(e) => {
                // a failed fetch is a receipt of `none` with its reason, never a guess
                let reason = format!("fetch failed: {}", self.secrets.redact(&e));
                return Ok(
                    json!({"supported": "none", "matched_quote": null, "similarity": 0,
                    "url": url, "fetched_at": null, "truncated": false, "reason": reason}),
                );
            }
        };
        // redact, then match: a matched quote can never hold a known secret
        let text = self.secrets.redact(page["text"].as_str().unwrap_or(""));
        let m = match_quote(&self.secrets.redact(quote), &text);
        let cut = m.text_truncated || page["truncated"].as_bool().unwrap_or(false);
        let reason = match (m.reason, cut) {
            (Some("no matching passage"), true) => Some(
                "no matching passage in the fetched text; the page text was cut, so the quote \
                 may lie beyond the cut",
            ),
            (r, _) => r,
        };
        let supported = match m.supported {
            Support::Full => "full",
            Support::Partial => "partial",
            Support::None => "none",
        };
        Ok(
            json!({"supported": supported, "matched_quote": m.matched_quote,
            "similarity": m.similarity, "url": page["url"].as_str().unwrap_or(url),
            "fetched_at": fetched_at, "truncated": cut, "reason": reason}),
        )
    }
}
