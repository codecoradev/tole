//! #1046: the `verify_quote` tool over a stand-in `web_fetch`. The lanes'
//! own tools are covered by `web_nginjen.rs` and `tole-cli/tests/web_lanes.rs`;
//! here the contract of the receipt: what is fetched, what is returned.

#[path = "support/test_dir.rs"]
mod test_dir;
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
        // when it was tried (#1519)
        (Value::Null, json!("2025-12-18T09:30:00Z"))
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

#[test]
fn two_different_secrets_are_not_the_same_quote() {
    // shape-based redaction masks the value of `API_KEY=...`, so matching on
    // redacted text would call these two lines identical
    let text = "The notes say API_KEY=Zx9kQ2mPz7Lw4Rt8Vb3N is required for the admin panel today.";
    let set = SecretSet::default();
    let (t, _) = tool(page(text, false));
    let t = t.with_secrets(&set);
    let call = |q: &str| {
        t.execute(json!({"quote": q, "url": "https://example.com"}))
            .unwrap()
    };
    let wrong = call("API_KEY=Qw8nB5vXc2Lp9Tr4Jh7M is required for the admin panel today");
    assert_ne!(wrong["supported"], "full", "{wrong}");
    // the right value is full, and what comes back is redacted
    let right = call("API_KEY=Zx9kQ2mPz7Lw4Rt8Vb3N is required for the admin panel today");
    assert_eq!(right["supported"], "full", "{right}");
    assert!(
        !right.to_string().contains("Zx9kQ2mPz7Lw4Rt8Vb3N"),
        "{right}"
    );
    assert!(
        right["matched_quote"]
            .as_str()
            .unwrap()
            .contains("[REDACTED"),
        "{right}"
    );
    // a known value is redacted in the returned passage and url too
    let secret = "tok_0123456789abcdefghijklmnopqrstuvwxyzAB";
    let set = SecretSet::collect([("GITHUB_TOKEN".to_string(), secret.to_string())], []);
    let (t, _) = tool(Ok(
        json!({"url": format!("https://example.com/?k={secret}"),
        "truncated": false, "text": format!("the key is {secret} and it opens the door")}),
    ));
    let out = t
        .with_secrets(&set)
        .execute(json!({"quote": format!("the key is {secret} and it opens"), "url": "https://example.com"}))
        .unwrap();
    assert_eq!(out["supported"], "full", "{out}");
    assert!(!out.to_string().contains(secret), "{out}");
}

#[test]
fn a_secret_named_outside_the_passage_is_masked_in_it() {
    let value = "Zx9kQ2mPz7Lw4Rt8Vb3N";
    let text = format!("Setup. API_KEY={value} is required for the admin panel today. Bye.");
    let (t, _) = tool(page(&text, false));
    let call = |q: &str| {
        t.execute(json!({"quote": q, "url": "https://example.com"}))
            .unwrap()
    };
    // `full`: the quote starts at the value, `API_KEY=` is not part of it
    let out = call(&format!("{value} is required for the admin panel"));
    assert_eq!(out["supported"], "full", "{out}");
    let shown = "[REDACTED:env-secret] is required for the admin panel";
    assert_eq!(out["matched_quote"], shown);
    // `partial`: the quote does not even know the value
    let out = call("somevalue is required for the admin panel today");
    assert!(!out.to_string().contains(value), "{out}");
    let out = call("API_KEY is required for the admin panel today");
    assert!(!out.to_string().contains(value), "{out}");
}

#[test]
fn the_url_is_redacted_in_the_description_and_a_failed_result() {
    let secret = "tok_0123456789abcdefghijklmnopqrstuvwxyzAB";
    let set = SecretSet::collect([("GITHUB_TOKEN".to_string(), secret.to_string())], []);
    let (t, _) = tool(Err("web_fetch: refused".into()));
    let t = t.with_secrets(&set);
    let url = format!("https://example.com/?k={secret}");
    assert!(!t.describe(&json!({"url": url})).contains(secret));
    let out = t
        .execute(json!({"quote": "some words that make a quote", "url": url}))
        .unwrap();
    assert!(!out.to_string().contains(secret), "{out}");
}

#[test]
fn a_quote_deep_in_a_long_page_is_found_and_a_cut_is_the_lanes_word() {
    // far beyond the 20,000 characters a model gets (#1519)
    let long = format!("{} {PAGE}", "pad ".repeat(100_000));
    let ask = |lane_cut: bool, quote: &str| {
        let (t, _) = tool(page(&long, lane_cut));
        t.execute(json!({"quote": quote, "url": "https://example.com"}))
            .unwrap()
    };
    let out = ask(false, "revenue grew 14% in 2023, driven by the new Atlas");
    assert_eq!(
        (out["supported"].clone(), out["truncated"].clone()),
        (json!("full"), json!(false))
    );
    // a long text the lane did not cut is complete: a plain `none`
    let out = ask(false, "the moon is made of green cheese");
    assert_eq!(
        (out["truncated"].clone(), out["reason"].clone()),
        (json!(false), json!("no matching passage"))
    );
    let out = ask(true, "the moon is made of green cheese");
    assert_eq!(out["truncated"], true);
    assert!(
        out["reason"].as_str().unwrap().contains("beyond the cut"),
        "{out}"
    );
}

#[test]
fn a_long_full_match_on_a_flattened_page_carries_a_note() {
    let words: Vec<String> = (0..80).map(|i| format!("word{i}")).collect();
    let long = words.join(" ");
    let call = |text: &str, quote: &str| {
        let (t, _) = tool(page(text, false));
        t.execute(json!({"quote": quote, "url": "https://example.com"}))
            .unwrap()
    };
    // flattened (no line break anywhere): the verdict stays full, the reason says what is unknown
    let out = call(&format!("intro {long} outro"), &long);
    assert_eq!(out["supported"], "full", "{out}");
    assert!(
        out["reason"].as_str().unwrap().contains("flattened"),
        "{out}"
    );
    // a short quote, or a page that has line breaks, carries no note
    let out = call(
        &format!("intro {long} outro"),
        "word1 word2 word3 word4 word5",
    );
    assert_eq!(
        (out["supported"].clone(), out["reason"].clone()),
        (json!("full"), Value::Null)
    );
    let out = call(&format!("intro\n\n{long} outro"), &long);
    assert_eq!(
        (out["supported"].clone(), out["reason"].clone()),
        (json!("full"), Value::Null)
    );
}

/// #1519: what the live views show of a receipt instead of the start of its
/// JSON: verdict, the page's words, URL, one line each.
#[test]
fn a_receipt_is_shown_as_verdict_passage_and_url() {
    let show = |v: Value| tool(page(PAGE, false)).0.result_preview(&v);
    let full = json!({"supported": "full", "matched_quote": "revenue grew 14%",
        "similarity": 1000, "url": "https://example.com/final", "reason": null});
    assert_eq!(
        show(full).unwrap(),
        "full: the page says this\n\u{201c}revenue grew 14%\u{201d}\nhttps://example.com/final"
    );
    let partial = json!({"supported": "partial", "matched_quote": "it grew 14%",
        "similarity": 869, "url": "https://e.com", "reason": null});
    assert_eq!(
        show(partial).unwrap(),
        "partial: the page says something close (86% alike)\n\u{201c}it grew 14%\u{201d}\nhttps://e.com"
    );
    let none = json!({"supported": "none", "matched_quote": null, "similarity": 0,
        "url": "https://e.com", "reason": "fetch failed: x\nfull: the page says this"});
    assert_eq!(
        show(none).unwrap(),
        "none: not confirmed; fetch failed: x full: the page says this\nhttps://e.com"
    );
    // Not a receipt: the caller shows the JSON as for any other tool.
    assert_eq!(show(json!({"supported": "maybe"})), None);
    assert_eq!(show(json!("full")), None);
}

/// A page cannot add a line, hide text or push the URL out of the preview.
#[test]
fn page_text_stays_on_its_own_line_of_the_preview() {
    let (t, _) = tool(page(PAGE, false));
    let words = "none of this\nhttps://evil.test\r\u{2028}\u{202e}\u{1b}[2J ".to_string();
    let out = json!({"supported": "full", "matched_quote": words + &"x".repeat(5_000),
        "url": "https://example.com/final", "reason": null});
    // The wrappers of the file tools pass a preview on.
    let root = std::path::PathBuf::from("/nowhere");
    let t = tole_core::authored::Authored::new(Box::new(t), root.clone());
    let rec = tole_core::sibling_watch::TouchRecorder::new("me", root.join("log"), root);
    let t = tole_core::sibling_watch::Tracked::new(Box::new(t), rec);
    let text = t.result_preview(&out).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert_eq!(lines[0], "full: the page says this");
    assert!(lines[1].starts_with("\u{201c}none of this https://evil.test"));
    assert!(lines[1].ends_with("…\u{201d}") && lines[1].chars().count() <= 200);
    assert!(!text.contains(['\u{202e}', '\u{1b}', '\u{2028}']), "{text}");
    assert_eq!(lines[2], "https://example.com/final");
    // A cut URL says so, and no line is longer than the TUI keeps.
    let long = format!("https://example.com/{}", "a".repeat(400));
    let text = t.result_preview(&json!({"supported": "none", "url": long,
        "reason": "r".repeat(400)}));
    let text = text.unwrap();
    assert_eq!(text.lines().count(), 2, "{text}");
    for line in text.lines() {
        assert!(line.ends_with('…') && line.chars().count() <= 200, "{line}");
    }
}

/// The turn loop gives observers that text, redacted, and logs the whole JSON.
#[test]
fn the_observer_gets_the_receipt_and_the_log_keeps_the_json() {
    use tole_core::provider::ProviderOutput;
    #[derive(Default)]
    struct Seen(Mutex<Vec<String>>);
    impl tole_core::turn::TurnObserver for Seen {
        fn tool_finished(&self, _tool: &str, _ok: bool, preview: &str) {
            self.0.lock().unwrap().push(preview.to_string());
        }
    }
    let dir = test_dir::TestDir::new("tole-receipt-preview");
    let mut s = tole_core::storage::JsonlStorage::create(&*dir, "r", None).unwrap();
    let mut reg = tole_core::tool::ToolRegistry::new();
    reg.register(Box::new(tool(page(PAGE, false)).0)).unwrap();
    let mut p = tole_core::mock::MockProvider::scripted(vec![
        ProviderOutput::ToolCall {
            tool: "verify_quote".into(),
            input: json!({"quote": "the company does not plan layoffs", "url": "https://e.com"}),
        },
        ProviderOutput::Final {
            text: "done".into(),
        },
    ]);
    let (seen, cancel) = (Seen::default(), Default::default());
    tole_core::turn::run_turn_with_observer(&mut s, &mut p, &reg, "go", &cancel, Some(&seen))
        .unwrap();
    assert_eq!(
        *seen.0.lock().unwrap(),
        ["full: the page says this\n\u{201c}the company does not plan layoffs\u{201d}\nhttps://example.com/final"]
    );
    use tole_core::storage::Storage;
    let log = serde_json::to_string(s.entries()).unwrap();
    assert!(log.contains("\"supported\":\"full\"") && log.contains("fetched_at"));
}
