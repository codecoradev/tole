//! #1046: the `verify_quote` tool over a stand-in `web_fetch`. The lanes'
//! own tools are covered by `web_nginjen.rs` and `tole-cli/tests/web_lanes.rs`;
//! here the contract of the receipt: what is fetched, what is returned.

use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tole_core::receipts::VerifyQuoteTool;
use tole_core::secrets::SecretSet;
use tole_core::tool::{Risk, Tool};

/// A `web_fetch` that returns a canned result and records its inputs.
struct FakeFetch {
    result: Result<Value, String>,
    seen: Arc<Mutex<Vec<Value>>>,
}

impl Tool for FakeFetch {
    fn name(&self) -> &str {
        "web_fetch"
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        self.seen.lock().unwrap().push(input);
        self.result.clone()
    }
}

const PAGE: &str = "Acme Corp reported that revenue grew 14% in 2023, driven by the new Atlas \
    product line. The CEO said the company does not plan layoffs.";

fn tool(result: Result<Value, String>) -> (VerifyQuoteTool, Arc<Mutex<Vec<Value>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let fetch = FakeFetch {
        result,
        seen: seen.clone(),
    };
    (
        VerifyQuoteTool::new(Box::new(fetch)).with_clock(|| 1_766_050_200),
        seen,
    )
}

fn page(text: &str, truncated: bool) -> Result<Value, String> {
    Ok(
        json!({"url": "https://example.com/final", "content_type": "text/html",
        "truncated": truncated, "text": text}),
    )
}

#[test]
fn a_full_receipt_carries_the_passage_the_url_and_the_time() {
    let (t, seen) = tool(page(PAGE, false));
    let out = t
        .execute(
            json!({"quote": "revenue grew 14% in 2023, driven by the NEW atlas product",
            "url": "https://example.com/start"}),
        )
        .unwrap();
    assert_eq!(out["supported"], "full");
    assert_eq!(
        out["matched_quote"],
        "revenue grew 14% in 2023, driven by the new Atlas product"
    );
    assert_eq!(out["similarity"], 1000);
    // the url the page was read from (after redirects), and the time of the read
    assert_eq!(out["url"], "https://example.com/final");
    assert_eq!(out["fetched_at"], "2025-12-18T09:30:00Z");
    assert_eq!(
        (out["truncated"].clone(), out["reason"].clone()),
        (json!(false), Value::Null)
    );
    // plain text is asked for, and the fetch tool is called once, with nothing else
    assert_eq!(
        *seen.lock().unwrap(),
        vec![json!({"url": "https://example.com/start", "format": "text"})]
    );
}

#[test]
fn partial_and_none_are_reported_as_they_are() {
    let (t, _) = tool(page(PAGE, false));
    let call = |q: &str| {
        t.execute(json!({"quote": q, "url": "https://example.com"}))
            .unwrap()
    };
    let p = call("revenue grew 12% in 2023, driven by the new Atlas product line");
    assert_eq!(p["supported"], "partial");
    assert!(p["matched_quote"].as_str().unwrap().contains("14%"), "{p}");
    let n = call("the moon is made of green cheese and nothing else");
    assert_eq!(
        (n["supported"].clone(), n["matched_quote"].clone()),
        (json!("none"), Value::Null)
    );
    assert_eq!(n["reason"], "no matching passage");
    let s = call("too short");
    assert_eq!(s["reason"], "quote too short to verify");
}

#[test]
fn a_fetch_failure_is_a_none_with_the_reason_never_a_guess() {
    let (t, _) = tool(Err("web_fetch: connection refused".into()));
    let out = t
        .execute(json!({"quote": "revenue grew 14% in 2023", "url": "https://example.com"}))
        .unwrap();
    assert_eq!(out["supported"], "none");
    assert_eq!(out["reason"], "fetch failed: web_fetch: connection refused");
    assert_eq!(
        (out["matched_quote"].clone(), out["fetched_at"].clone()),
        (Value::Null, Value::Null)
    );
    assert_eq!(out["url"], "https://example.com");
}

#[test]
fn a_cut_page_says_a_none_may_lie_beyond_the_cut() {
    let (t, _) = tool(page(PAGE, true));
    let out = t
        .execute(json!({"quote": "the moon is made of green cheese", "url": "https://example.com"}))
        .unwrap();
    assert_eq!(
        (out["supported"].clone(), out["truncated"].clone()),
        (json!("none"), json!(true))
    );
    assert!(
        out["reason"].as_str().unwrap().contains("beyond the cut"),
        "{out}"
    );
    // a hit on a cut page is still a hit
    let hit = t
        .execute(json!({"quote": "the CEO said the company does not plan layoffs", "url": "https://example.com"}))
        .unwrap();
    assert_eq!(
        (hit["supported"].clone(), hit["truncated"].clone()),
        (json!("full"), json!(true))
    );
}

#[test]
fn a_known_secret_never_appears_in_a_matched_quote_or_an_error() {
    let secret = "tok_0123456789abcdefghijklmnopqrstuvwxyzAB";
    let set = SecretSet::collect([("GITHUB_TOKEN".to_string(), secret.to_string())], []);
    let text = format!("The deploy log says the token is {secret} and nothing else matters here.");
    let (t, _) = tool(page(&text, false));
    let t = t.with_secrets(&set);
    for quote in [
        "the deploy log says the token is and nothing else".to_string(),
        format!("the deploy log says the token is {secret} and nothing else"),
    ] {
        let out = t
            .execute(json!({"quote": quote, "url": "https://example.com"}))
            .unwrap();
        assert!(!out.to_string().contains(secret), "{out}");
        assert_ne!(out["supported"], "none", "{out}");
    }
    let (t, _) = tool(Err(format!("web_fetch: refused {secret}")));
    let out = t
        .with_secrets(&set)
        .execute(json!({"quote": "a b c d e f", "url": "https://example.com"}))
        .unwrap();
    assert!(!out.to_string().contains(secret), "{out}");
}

#[test]
fn the_call_is_checked_and_the_tool_is_read_only() {
    let (t, seen) = tool(page(PAGE, false));
    assert_eq!((t.name(), t.risk()), ("verify_quote", Risk::ReadOnly));
    for bad in [
        json!({"url": "https://example.com"}),
        json!({"quote": "  ", "url": "https://x"}),
        json!({"quote": "some words that make a quote"}),
        json!({}),
    ] {
        assert!(t.execute(bad).is_err());
    }
    assert!(seen.lock().unwrap().is_empty(), "no fetch for a bad call");
    let spec = t.spec().unwrap();
    assert_eq!(spec["required"], json!(["quote", "url"]));
    assert!(t
        .describe(&json!({"url": "https://example.com"}))
        .contains("https://example.com"));
}
