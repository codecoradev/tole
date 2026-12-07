//! The non-2xx and transport error paths of the OpenAI provider (a child module of `provider::openai`, kept in `tests/unit` for the size guard).

use super::*;
use crate::entry::{Entry, EntryType};

/// One-shot mock answering with a raw HTTP response (status line,
/// extra headers and body supplied by the caller; `content_length`
/// may lie to simulate a cut body).
fn serve_raw(status: &str, headers: &str, body: &str, content_length: usize) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let resp = format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {content_length}\r\nConnection: close\r\n\r\n{body}"
    );
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            use std::io::{Read, Write};
            let mut buf = [0u8; 8192];
            let _ = s.read(&mut buf);
            let _ = s.write_all(resp.as_bytes());
        }
    });
    format!("http://{addr}/v1")
}

fn complete_err(base_url: String, streaming: bool) -> String {
    let cfg = OpenAiConfig {
        base_url,
        api_key: "sk-secret".into(),
        model: "m".into(),
    };
    let mut p = OpenAiProvider::new(cfg).with_streaming(streaming);
    let t = vec![Entry {
        id: "u1".into(),
        parent_id: None,
        seq: 0,
        kind: EntryType::new(EntryType::MESSAGE),
        payload: json!({ "role": "user", "text": "hi" }),
        timestamp: 0,
    }];
    p.complete(&t).unwrap_err().0
}

/// The same message without the body must classify identically.
fn assert_classified_like_bare(msg: &str, bare: &str) {
    assert_eq!(
        crate::failover::is_failover_error(msg),
        crate::failover::is_failover_error(bare),
        "{msg}"
    );
    assert_eq!(
        crate::turn::is_transient_provider_error(msg),
        crate::turn::is_transient_provider_error(bare),
        "{msg}"
    );
}

/// Serves `replies` (status, body) one connection each, in order;
/// returns the base url and every request body it saw.
fn serve_script(
    replies: Vec<(&'static str, String)>,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = std::sync::Arc::clone(&seen);
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for (status, body) in replies {
            let Ok((mut s, _)) = listener.accept() else {
                return;
            };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    if let Ok(v) = serde_json::from_slice::<Value>(&buf[h + 4..]) {
                        log.lock().unwrap().push(v);
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });
    (format!("http://{addr}/v1"), seen)
}

fn ok_body() -> String {
    json!({"choices": [{"index": 0, "finish_reason": "stop",
        "message": {"role": "assistant", "content": "done"}}]})
    .to_string()
}

fn user_turn() -> Vec<Entry> {
    vec![Entry {
        id: "u1".into(),
        parent_id: None,
        seq: 0,
        kind: EntryType::new(EntryType::MESSAGE),
        payload: json!({ "role": "user", "text": "hi" }),
        timestamp: 0,
    }]
}

fn effort_provider(url: String, effort: Option<&str>) -> OpenAiProvider {
    let cfg = OpenAiConfig::new(url, "m", "sk-secret");
    OpenAiProvider::new(cfg)
        .with_streaming(false)
        .with_reasoning_effort(effort.map(str::to_string))
}

#[test]
fn rejected_reasoning_effort_gets_one_degraded_retry_that_is_recorded() {
    let rejection = json!({"error": {"message":
        "Unrecognized request argument supplied: reasoning_effort"}})
    .to_string();
    let (url, seen) = serve_script(vec![
        ("400 Bad Request", rejection),
        ("200 OK", ok_body()),
        ("200 OK", ok_body()),
    ]);
    let mut p = effort_provider(url, Some("high"));
    let t = user_turn();
    let out = p.complete(&t).expect("the degraded retry succeeds");
    assert_eq!(
        out,
        ProviderOutput::Final {
            text: "done".into()
        }
    );
    {
        let bodies = seen.lock().unwrap();
        assert_eq!(bodies.len(), 2, "one rejected call + ONE retry");
        assert_eq!(bodies[0]["reasoning_effort"], json!("high"));
        assert!(bodies[1].get("reasoning_effort").is_none(), "{}", bodies[1]);
    }
    let rec = p.last_degraded().expect("the rejection is recorded");
    assert_eq!(rec["param"], json!("reasoning_effort"));
    assert_eq!(rec["level"], json!("high"));
    // The rejection is remembered: later calls do not re-send it.
    p.complete(&t).unwrap();
    assert_eq!(seen.lock().unwrap().len(), 3, "no second rejected call");
    assert!(seen.lock().unwrap()[2].get("reasoning_effort").is_none());
    assert!(p.last_degraded().is_none(), "describes THIS call only");
}

#[test]
fn a_400_that_does_not_name_the_parameter_is_not_retried() {
    let (url, seen) = serve_script(vec![
        ("400 Bad Request", r#"{"error":"bad messages"}"#.into()),
        ("200 OK", ok_body()),
    ]);
    let mut p = effort_provider(url, Some("high"));
    let err = p.complete(&user_turn()).unwrap_err().0;
    assert!(err.starts_with("http status: 400"), "{err}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(p.last_degraded().is_none());
}

#[test]
fn a_400_naming_it_without_an_effort_set_is_not_retried() {
    let (url, seen) = serve_script(vec![
        ("400 Bad Request", "reasoning_effort is odd".into()),
        ("200 OK", ok_body()),
    ]);
    let mut p = effort_provider(url, None);
    assert!(p.complete(&user_turn()).is_err());
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn a_failed_degraded_retry_surfaces_its_own_error() {
    let (url, seen) = serve_script(vec![
        (
            "400 Bad Request",
            "unknown parameter: reasoning_effort".into(),
        ),
        ("429 Too Many Requests", "slow down".into()),
    ]);
    let mut p = effort_provider(url, Some("low"));
    let err = p.complete(&user_turn()).unwrap_err().0;
    assert!(err.starts_with("http status: 429"), "{err}");
    assert_eq!(seen.lock().unwrap().len(), 2, "still bounded to one retry");
}

#[test]
fn json_error_body_reaches_the_error_text() {
    let body = r#"{"error":{"message":"maximum context length is 131072 tokens","code":"context_length_exceeded"}}"#;
    for streaming in [false, true] {
        let url = serve_raw(
            "400 Bad Request",
            "Content-Type: application/json\r\n",
            body,
            body.len(),
        );
        let err = complete_err(url, streaming);
        assert_eq!(err, format!("http status: 400 Bad Request — {body}"));
        assert_classified_like_bare(&err, "http status: 400 Bad Request");
        assert!(!crate::turn::is_transient_provider_error(&err));
    }
}

#[test]
fn retry_after_is_surfaced_and_429_stays_transient() {
    let body = "rate limited";
    let url = serve_raw(
        "429 Too Many Requests",
        "Retry-After: 7\r\n",
        body,
        body.len(),
    );
    let err = complete_err(url, false);
    assert_eq!(
        err,
        "http status: 429 Too Many Requests (retry-after: 7) — rate limited"
    );
    assert_classified_like_bare(&err, "http status: 429 Too Many Requests");
    assert!(crate::turn::is_transient_provider_error(&err));
    assert!(crate::failover::is_failover_error(&err));
}

#[test]
fn html_body_is_capped_and_the_key_scrubbed() {
    let body = format!("<html>key sk-secret {}</html>", "x".repeat(500));
    let url = serve_raw(
        "503 Service Unavailable",
        "Content-Type: text/html\r\n",
        &body,
        body.len(),
    );
    let err = complete_err(url, false);
    assert!(err.starts_with("http status: 503 Service Unavailable — <html>key «TOLE_API_KEY» xxx"));
    assert!(!err.contains("sk-secret"));
    let snippet = err.split_once(" — ").unwrap().1;
    assert_eq!(snippet.chars().count(), 200);
    assert_classified_like_bare(&err, "http status: 503 Service Unavailable");
    assert!(crate::failover::is_failover_error(&err));
}

#[test]
fn unreadable_body_is_marked() {
    // Content-Length promises 100 bytes, 5 arrive, then the socket closes.
    let url = serve_raw("500 Internal Server Error", "", "oops!", 100);
    let err = complete_err(url, false);
    assert_eq!(
        err,
        "http status: 500 Internal Server Error — <unreadable body>"
    );
    assert_classified_like_bare(&err, "http status: 500 Internal Server Error");
}

#[test]
fn body_text_cannot_flip_transient_classification() {
    for (status, body) in [
        ("400 Bad Request", "resulted in 142900 tokens"),
        ("422 Unprocessable Entity", "invalid timeout value"),
        ("401 Unauthorized", "token timeout"),
    ] {
        let url = serve_raw(status, "", body, body.len());
        let err = complete_err(url, false);
        assert!(err.ends_with(body), "{err}");
        assert!(!crate::turn::is_transient_provider_error(&err), "{err}");
    }
}

#[test]
fn models_probes_keep_their_non_2xx_behaviour() {
    for (status, code) in [("401 Unauthorized", "401"), ("404 Not Found", "404")] {
        let body = r#"{"error":"nope"}"#;
        let url = serve_raw(
            status,
            "Content-Type: application/json\r\n",
            body,
            body.len(),
        );
        let err = fetch_model_ids(&url, "sk-secret").unwrap_err();
        assert_eq!(err, format!("models probe: http status: {code}"));
        let url = serve_raw(
            status,
            "Content-Type: application/json\r\n",
            body,
            body.len(),
        );
        let err = fetch_context_window(&url, "sk-secret", "m", Duration::from_secs(3)).unwrap_err();
        assert_eq!(err, format!("models probe: http status: {code}"));
    }
}
#[test]
fn image_rejection_from_the_server_becomes_a_capability_error() {
    let url = serve_raw(
        "400 Bad Request",
        "Content-Type: application/json\r\n",
        r#"{"error":{"message":"image_url content is not supported by this model"}}"#,
        68,
    );
    let ws = crate::test_dir::TestDir::new("tole-cap");
    let ws = ws.canonicalize().unwrap();
    let png = [0x89u8, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
    std::fs::write(ws.join("a.png"), png).unwrap();
    let r = crate::image::resolve("a.png", std::slice::from_ref(&ws), None).unwrap();
    let mut e = Entry {
        id: "e1".into(),
        parent_id: None,
        seq: 0,
        kind: EntryType::new(EntryType::MESSAGE),
        payload: json!({ "role": "user", "text": "hi" }),
        timestamp: 0,
    };
    e.payload["images"] = json!([r.to_value()]);
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "k"))
        .with_streaming(false)
        .with_image_roots(vec![ws]);
    let err = p.complete(&[e]).unwrap_err();
    assert!(err.0.contains("model-capability"), "{err}");
}
