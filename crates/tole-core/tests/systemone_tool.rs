//! Unit-style tests of the `systemone_decide` tool. Moved out of `src/systemone.rs` (#1046
//! size offset): they only use the public API of the crate.

use serde_json::{json, Map, Value};
use tole_core::systemone::SystemOneTool;
use tole_core::tool::Tool;

fn hosted() -> SystemOneTool {
    SystemOneTool::new("https://api.typesafe.ai/v1/systemone", "k")
}

fn selfhosted() -> SystemOneTool {
    SystemOneTool::new("http://127.0.0.1:1/decide", "k")
}

/// One-shot mock: answers a single request with the given status line
/// and raw body, returns the endpoint URL.
fn one_shot(status: &'static str, body: String) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 8192];
            let _ = s.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });
    format!("http://{addr}/decide")
}

fn q() -> Value {
    json!({"state": "s", "questions": [{"id": "q", "type": "noul"}]})
}

#[test]
fn request_shape_choice_score_noul() {
    let body = hosted()
        .build_request(&json!({
            "state": "ticket: refund me now",
            "questions": [
                {"id": "intent", "type": "choice", "instructions": "What do they want?",
                 "criteria": {"refund": "money back", "technical": "a bug"}},
                {"id": "urgency", "type": "score",
                 "criteria": ["routine", "soon", "critical"]},
                {"id": "escalate", "type": "noul"}
            ]
        }))
        .unwrap();
    assert_eq!(body["model"], json!("jev-latest"));
    assert_eq!(body["questions"]["intent"]["type"], json!("choice"));
    assert_eq!(
        body["questions"]["intent"]["criteria"]["refund"],
        json!("money back")
    );
    assert_eq!(body["questions"]["urgency"]["type"], json!("score"));
    assert_eq!(body["questions"]["escalate"]["type"], json!("noul"));
    assert!(body["questions"]["escalate"].get("criteria").is_none());
}

#[test]
fn backend_caps_hosted_vs_selfhosted() {
    let many: Map<String, Value> = (0..30).map(|i| (format!("o{i}"), json!(null))).collect();
    let q = json!({"state": "s", "questions": [
        {"id": "q", "type": "choice", "criteria": many}
    ]});
    // hosted: 30 options fine; self-hosted profile: refused
    assert!(hosted().build_request(&q).is_ok());
    let err = selfhosted().build_request(&q).unwrap_err();
    assert!(err.contains("cap of 20"), "{err}");

    // state size: hosted 64KB, self-hosted 4KB
    let big_state = "x".repeat(5_000);
    let q = json!({"state": big_state, "questions": [{"id": "q", "type": "noul"}]});
    assert!(hosted().build_request(&q).is_ok());
    assert!(selfhosted()
        .build_request(&q)
        .unwrap_err()
        .contains("state is"));
}

#[test]
fn model_field_policy() {
    let q = json!({"state": "s", "questions": [{"id": "q", "type": "noul"}]});
    let b = selfhosted().build_request(&q).unwrap();
    assert!(
        b.get("model").is_none(),
        "self-hosted omits model unless asked"
    );
    let b = hosted().build_request(&q).unwrap();
    assert_eq!(b["model"], json!("jev-latest"));
    let b = selfhosted()
        .build_request(&json!({"state": "s", "model": "custom", "questions": [
            {"id": "q", "type": "noul"}
        ]}))
        .unwrap();
    assert_eq!(b["model"], json!("custom"));
}

#[test]
fn validation_refuses_before_any_traffic() {
    let t = hosted();
    assert!(t
        .build_request(&json!({"questions": [{"id": "q", "type": "noul"}]}))
        .is_err());
    assert!(t
        .build_request(&json!({"state": "s", "questions": []}))
        .is_err());
    assert!(t
        .build_request(&json!({"state": "s", "questions": [
            {"id": "q", "type": "telepathy"}
        ]}))
        .is_err());
    assert!(t
        .build_request(&json!({"state": "s", "questions": [
            {"id": "q", "type": "score", "criteria": ["only-one-level"]}
        ]}))
        .is_err());
    assert!(t
        .build_request(&json!({"state": "s", "questions": [
            {"id": "q", "type": "noul"}, {"id": "q", "type": "noul"}
        ]}))
        .is_err());
    // describe() shows shape only — never state content
    let d = t.describe(&json!({"state": "SECRET-STATE-MATERIAL", "questions": [
        {"id": "q", "type": "noul"}
    ]}));
    assert!(!d.contains("SECRET-STATE-MATERIAL"), "{d}");
    assert!(d.contains("1 typed question"), "{d}");
}

/// End-to-end against a local mock System One server: happy path
/// returns answers verbatim; 429 surfaces as an honest error.
#[test]
fn live_roundtrip_against_mock_server() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let answered = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hits = std::sync::Arc::clone(&answered);
    std::thread::spawn(move || {
        for (i, stream) in listener.incoming().enumerate() {
            let Ok(mut s) = stream else { continue };
            let mut buf = [0u8; 8192];
            let _ = s.read(&mut buf);
            let body = if i == 0 {
                json!({"model": "mock", "answers": {
                    "intent": {"choice": "refund", "probabilities": {"refund": 0.9, "technical": 0.1}, "confidence": 0.82},
                    "escalate": {"noul": 0.97}
                }, "usage": {"input_tokens": 10, "output_tokens": 0}})
                .to_string()
            } else {
                json!({"error": "slow down"}).to_string()
            };
            let status = if i == 0 {
                "200 OK"
            } else {
                "429 Too Many Requests"
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    });
    let tool = SystemOneTool::new(format!("http://{addr}/decide"), "k");
    let out = tool
        .execute(json!({"state": "refund ticket", "questions": [
            {"id": "intent", "type": "choice",
             "criteria": {"refund": "money back", "technical": "bug"}},
            {"id": "escalate", "type": "noul"}
        ]}))
        .unwrap();
    assert_eq!(out["answers"]["intent"]["choice"], json!("refund"));
    assert_eq!(out["answers"]["intent"]["confidence"], json!(0.82));
    assert_eq!(out["answers"]["escalate"]["noul"], json!(0.97));

    let err = tool
        .execute(json!({"state": "s", "questions": [{"id": "q", "type": "noul"}]}))
        .unwrap_err();
    assert!(err.contains("rate limited"), "{err}");
    assert!(err.contains("slow down"), "{err}");
    assert!(!err.contains("no error body"), "{err}");
}

/// #595: model-written `state`, question ids and instructions never
/// carry a known secret (nor the tool's own key) to the backend.
#[test]
fn decision_request_is_redacted() {
    let secrets = tole_core::secrets::SecretSet::collect(
        [(
            "TOLE_TEST_S1_TOKEN".to_string(),
            "s1-other-secret-99".to_string(),
        )],
        std::iter::empty(),
    );
    let tool = SystemOneTool::new("https://api.typesafe.ai/v1/systemone", "sk-s1-own-key-1")
        .with_secrets(&secrets);
    let body = tool
        .build_request(&json!({
            "state": {"note": "s1-other-secret-99 and sk-s1-own-key-1"},
            "questions": [{"id": "q", "type": "noul", "instructions": "use s1-other-secret-99"}]
        }))
        .unwrap()
        .to_string();
    assert!(
        !body.contains("s1-other-secret-99") && !body.contains("sk-s1-own-key-1"),
        "{body}"
    );
    assert!(
        body.contains("«TOLE_TEST_S1_TOKEN» and «SYSTEMONE_API_KEY»"),
        "{body}"
    );
    assert!(body.contains("use «TOLE_TEST_S1_TOKEN»"), "{body}");
}

#[test]
fn http_500_json_body_is_surfaced_without_key() {
    let url = one_shot(
        "500 Internal Server Error",
        json!({"message": "model crashed: shard 7"}).to_string(),
    );
    let err = SystemOneTool::new(url, "sk-secret-key")
        .execute(q())
        .unwrap_err();
    assert!(err.contains("HTTP 500"), "{err}");
    assert!(err.contains("model crashed: shard 7"), "{err}");
    assert!(!err.contains("sk-secret-key"), "{err}");
}

#[test]
fn http_error_non_json_or_empty_body_stays_honest() {
    let url = one_shot("502 Bad Gateway", "<html>upstream down</html>".into());
    let err = SystemOneTool::new(url, "k").execute(q()).unwrap_err();
    assert!(err.contains("HTTP 502"), "{err}");
    assert!(err.contains("upstream down"), "{err}");

    let url = one_shot("503 Service Unavailable", String::new());
    let err = SystemOneTool::new(url, "k").execute(q()).unwrap_err();
    assert!(err.contains("HTTP 503"), "{err}");
    assert!(err.contains("no error body"), "{err}");
}

#[test]
fn huge_error_body_is_bounded() {
    let url = one_shot(
        "500 Internal Server Error",
        json!({"error": "x".repeat(100_000)}).to_string(),
    );
    let err = SystemOneTool::new(url, "k").execute(q()).unwrap_err();
    assert!(err.contains("HTTP 500"), "{err}");
    assert!(err.chars().count() < 700, "{}", err.chars().count());
}
