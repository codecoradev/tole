//! `verify_quote` (#1046): a receipt for one claimed quote. It runs the
//! session's own `web_fetch` tool (every lane: the vetting of the URL, the
//! SSRF guard, robots.txt, the size caps and the secret refusal are that
//! tool's, no second fetch path) and gives the text to the matcher of
//! [`match_quote`](super::match_quote).

use super::{locate, one_line, Support};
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
    /// `fetch` must be the session's `web_fetch` lane, built with
    /// `with_whole_text(true)` so that a quote deep in a long page is found. A
    /// lane that cuts its text must say so (`truncated`).
    pub fn new(fetch: Box<dyn Tool>) -> Self {
        Self {
            fetch,
            secrets: SecretSet::default(),
            now: unix_now,
        }
    }

    /// Redact what is returned (the matched quote, the URL, an error) with
    /// these secrets.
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
        let url = self.secrets.redact(input["url"].as_str().unwrap_or("?"));
        format!("verify a quote against {url}")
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
    fn result_preview(&self, output: &Value) -> Option<String> {
        super::preview::lines(output)
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        let arg = |k: &str| input[k].as_str().map(str::trim).filter(|s| !s.is_empty());
        let quote = arg("quote").ok_or("verify_quote: 'quote' is required")?;
        let url = arg("url").ok_or("verify_quote: 'url' is required")?;
        let fetched_at = rfc3339((self.now)());
        let red = |t: &str| self.secrets.redact(t).into_owned();
        let page = match self.fetch.execute(json!({"url": url, "format": "text"})) {
            Ok(p) => p,
            Err(e) => {
                // a failed fetch is a receipt of `none` with its reason, never a guess
                return Ok(
                    json!({"supported": "none", "matched_quote": null, "similarity": 0,
                    "url": red(url), "fetched_at": fetched_at, "truncated": false,
                    "reason": format!("fetch failed: {}", red(&e))}),
                );
            }
        };
        // Match on the raw text and quote (redacting first could make two different
        // secrets look alike); redact what is returned, by what the whole page shows:
        // `API_KEY=` before the passage tells that its first word is a secret.
        let text = page["text"].as_str().unwrap_or("");
        let m = locate(quote, text);
        let cut = m.text_truncated || page["truncated"].as_bool().unwrap_or(false);
        let matched = m
            .passage
            .map(|p| red(&one_line(&self.secrets.redact_passage(text, p))));
        let flat = !text.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']);
        let long = matched
            .as_deref()
            .is_some_and(|q| q.split_whitespace().count() > 60 || q.len() > 400);
        let reason = match (m.reason, m.supported, cut) {
            (Some("no matching passage"), _, true) => Some(
                "no matching passage in the fetched text; the page text was cut, so the quote \
                 may lie beyond the cut",
            ),
            (None, Support::Full, _) if flat && long => Some(
                "page text is flattened; block boundaries unknown, the passage may span blocks",
            ),
            (r, _, _) => r,
        };
        let supported = match m.supported {
            Support::Full => "full",
            Support::Partial => "partial",
            Support::None => "none",
        };
        Ok(json!({"supported": supported, "matched_quote": matched,
            "similarity": m.similarity, "url": red(page["url"].as_str().unwrap_or(url)),
            "fetched_at": fetched_at, "truncated": cut, "reason": reason}))
    }
}
