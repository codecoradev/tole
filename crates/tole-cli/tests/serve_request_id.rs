//! #1355: an optional `request_id` on `POST /sessions/{id}/prompt`, end to end
//! over the REAL `tole serve` and a provider mock that COUNTS its completion
//! calls, so "no second turn" is a number and not an inference from the log.
//!
//! The id is recorded on the user entry of the session log, so a repeat is
//! found there: after the turn settled (the first answer again, no model call),
//! while it runs (409, naming the original entry), after a restart of the
//! server, and refused when the text differs.

// Spawns the real `tole serve` binary (`shell-tools` feature, #349).
#![cfg(feature = "shell-tools")]

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

mod common;
mod serve_harness;
use serve_harness::{new_session, Serve};

/// A provider mock that answers `answer <n>` to its n-th completion call,
/// holds a call whose body has `HOLD` until `gate` opens, and fails one whose
/// body has `FAIL` with a 400. Returns the base URL and the call counter.
fn counting_mock(gate: Arc<common::Gate>) -> (String, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let counter = Arc::clone(&calls);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (counter, gate) = (Arc::clone(&counter), Arc::clone(&gate));
            std::thread::spawn(move || answer(stream, &counter, &gate));
        }
    });
    (base, calls)
}

fn answer(mut s: std::net::TcpStream, calls: &AtomicUsize, gate: &common::Gate) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let (head, body) = loop {
        let n = s.read(&mut chunk).unwrap_or(0);
        buf.extend_from_slice(&chunk[..n]);
        if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..h]).to_string();
            let len = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse().unwrap_or(0))
                })
                .unwrap_or(0usize);
            if buf.len() >= h + 4 + len {
                break (
                    head,
                    String::from_utf8_lossy(&buf[h + 4..h + 4 + len]).to_string(),
                );
            }
        }
        if n == 0 {
            return;
        }
    };
    fn reply(s: &mut std::net::TcpStream, status: &str, data: &str) {
        let _ = s.write_all(
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                data.len()
            )
            .as_bytes(),
        );
    }
    if !head.starts_with("POST") || !head.contains("/chat/completions") {
        return reply(&mut s, "404 Not Found", "{}");
    }
    let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
    if body.contains("HOLD") {
        gate.hold();
    }
    if body.contains("FAIL") {
        return reply(
            &mut s,
            "400 Bad Request",
            r#"{"error":{"message":"scripted failure"}}"#,
        );
    }
    let text = format!("answer {n}");
    let usage = json!({"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2});
    let streamed = serde_json::from_str::<Value>(&body).is_ok_and(|b| b["stream"] == true);
    if streamed {
        // The provider streams: one content delta, then the usage frame.
        let delta =
            json!({"choices": [{"index": 0, "delta": {"content": text}, "finish_reason": null}]});
        let out = format!(
            "data: {delta}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({"choices": [], "usage": usage})
        );
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}",
            out.len()
        );
        let _ = s.write_all(head.as_bytes());
        return;
    }
    let data = json!({
        "id": "c", "object": "chat.completion", "created": 1, "model": "mock",
        "choices": [{"index": 0, "finish_reason": "stop",
            "message": {"role": "assistant", "content": text}}],
        "usage": usage
    });
    reply(&mut s, "200 OK", &data.to_string());
}

fn submit(serve: &Serve, id: &str, body: Value) -> (u16, Value) {
    serve.http(
        "POST",
        &format!("/sessions/{id}/prompt"),
        Some(&body.to_string()),
    )
}

fn entries(serve: &Serve, id: &str) -> Vec<Value> {
    let (code, page) = serve.http("GET", &format!("/sessions/{id}/entries?limit=500"), None);
    assert_eq!(code, 200, "{page}");
    page["entries"].as_array().unwrap().clone()
}

fn user_entries_with_id(serve: &Serve, id: &str, request_id: &str) -> Vec<Value> {
    entries(serve, id)
        .into_iter()
        .filter(|e| e["payload"]["role"] == "user" && e["payload"]["request_id"] == request_id)
        .collect()
}

#[test]
fn a_repeat_after_the_turn_settled_gets_the_first_answer_and_no_model_call() {
    let (base, calls) = counting_mock(common::Gate::new());
    let serve = Serve::spawn(&base);
    let id = new_session(&serve);
    let (code, first) = submit(&serve, &id, json!({"text": "hello", "request_id": "r-1"}));
    assert_eq!(code, 200, "{first}");
    assert_eq!(
        (first["stopReason"].as_str(), first["text"].as_str()),
        (Some("end_turn"), Some("answer 1"))
    );
    assert!(
        first.get("duplicate").is_none(),
        "the first answer is not marked: {first}"
    );
    let before = entries(&serve, &id).len();

    for _ in 0..2 {
        let (code, again) = submit(&serve, &id, json!({"text": "hello", "request_id": "r-1"}));
        assert_eq!(code, 200, "{again}");
        assert_eq!(again["text"], "answer 1", "the ORIGINAL answer: {again}");
        assert_eq!(again["stopReason"], "end_turn");
        assert_eq!(again["duplicate"], true);
        assert!(
            again["entry"].as_str().is_some_and(|e| e.starts_with("e_")),
            "{again}"
        );
    }
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "no model call for a repeat"
    );
    assert_eq!(
        entries(&serve, &id).len(),
        before,
        "nothing is appended for a repeat"
    );

    // The id is on the user entry of the log, and `entry` names that entry.
    let recorded = user_entries_with_id(&serve, &id, "r-1");
    assert_eq!(recorded.len(), 1, "{recorded:?}");
    let (_, again) = submit(&serve, &id, json!({"text": "hello", "request_id": "r-1"}));
    assert_eq!(again["entry"], recorded[0]["id"]);

    // Another id is a new submission, also with the same text.
    let (code, next) = submit(&serve, &id, json!({"text": "hello", "request_id": "r-2"}));
    assert_eq!(
        (code, next["text"].as_str()),
        (200, Some("answer 2")),
        "{next}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_prompt_the_log_stores_redacted_is_still_a_repeat() {
    // The log holds the prompt after redaction (a key-shaped string is masked),
    // so a repeat is compared with the redacted text, not refused as another one.
    let (base, calls) = counting_mock(common::Gate::new());
    let serve = Serve::spawn(&base);
    let id = new_session(&serve);
    let key = ["ghp", "_aB3dE5gH7jK9mN1pQ3rS5tU7vW9xY1zA3bC5"].concat();
    let body = json!({"text": format!("my token is {key} ok"), "request_id": "r-key"});
    let (code, first) = submit(&serve, &id, body.clone());
    assert_eq!(code, 200, "{first}");
    let (code, again) = submit(&serve, &id, body);
    assert_eq!(code, 200, "{again}");
    assert_eq!(again["duplicate"], true, "{again}");
    assert_eq!(again["text"], first["text"]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_repeat_while_the_turn_runs_is_a_409_naming_the_original_entry() {
    let gate = common::Gate::new();
    let (base, calls) = counting_mock(Arc::clone(&gate));
    let serve = Arc::new(Serve::spawn(&base));
    let id = new_session(&serve);
    let runner = {
        let (serve, id) = (Arc::clone(&serve), id.clone());
        std::thread::spawn(move || {
            submit(
                &serve,
                &id,
                json!({"text": "HOLD this", "request_id": "slow-1"}),
            )
        })
    };
    gate.wait_entered();

    let (code, body) = submit(
        &serve,
        &id,
        json!({"text": "HOLD this", "request_id": "slow-1"}),
    );
    assert_eq!(code, 409, "{body}");
    assert_eq!(body["reason"], "running");
    let original = user_entries_with_id(&serve, &id, "slow-1");
    assert_eq!(original.len(), 1, "{original:?}");
    assert_eq!(body["entry"], original[0]["id"]);
    // An id of its own is the plain busy refusal of a second prompt.
    let (code, body) = submit(
        &serve,
        &id,
        json!({"text": "other", "request_id": "slow-2"}),
    );
    assert_eq!(code, 409, "{body}");
    assert!(body["error"].as_str().unwrap().contains("busy"), "{body}");
    assert!(user_entries_with_id(&serve, &id, "slow-2").is_empty());

    gate.open();
    let (code, done) = runner.join().unwrap();
    assert_eq!(
        (code, done["text"].as_str()),
        (200, Some("answer 1")),
        "{done}"
    );
    let (code, again) = submit(
        &serve,
        &id,
        json!({"text": "HOLD this", "request_id": "slow-1"}),
    );
    assert_eq!(
        (code, again["text"].as_str(), &again["duplicate"]),
        (200, Some("answer 1"), &json!(true)),
        "{again}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1, "one model call in all");
}

#[test]
fn a_repeat_after_a_server_restart_is_still_a_repeat() {
    let (base, calls) = counting_mock(common::Gate::new());
    let mut first = Serve::spawn(&base);
    let id = new_session(&first);
    let (code, body) = submit(
        &first,
        &id,
        json!({"text": "once", "request_id": "durable:1"}),
    );
    assert_eq!(
        (code, body["text"].as_str()),
        (200, Some("answer 1")),
        "{body}"
    );
    first.kill();

    let second = Serve::spawn_in(&base, first.dir.clone(), false);
    let resume = json!({"resume": id}).to_string();
    let (code, body) = second.http("POST", "/sessions", Some(&resume));
    assert_eq!((code, &body["resumed"]), (200, &json!(true)), "{body}");
    let (code, again) = submit(
        &second,
        &id,
        json!({"text": "once", "request_id": "durable:1"}),
    );
    assert_eq!(code, 200, "{again}");
    assert_eq!(
        (again["text"].as_str(), &again["duplicate"]),
        (Some("answer 1"), &json!(true))
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "the restart did not ask the model again"
    );
    assert_eq!(user_entries_with_id(&second, &id, "durable:1").len(), 1);
}

#[test]
fn the_same_id_with_another_text_is_refused_and_asks_nothing() {
    let (base, calls) = counting_mock(common::Gate::new());
    let serve = Serve::spawn(&base);
    let id = new_session(&serve);
    submit(
        &serve,
        &id,
        json!({"text": "first text", "request_id": "r-9"}),
    );
    let before = entries(&serve, &id).len();
    let (code, body) = submit(
        &serve,
        &id,
        json!({"text": "second text", "request_id": "r-9"}),
    );
    assert_eq!(code, 409, "{body}");
    assert_eq!(body["reason"], "different_prompt");
    assert!(body["entry"].as_str().is_some(), "{body}");
    // A text that only starts like the first one is another text too.
    let (code, body) = submit(&serve, &id, json!({"text": "first", "request_id": "r-9"}));
    assert_eq!(
        (code, &body["reason"]),
        (409, &json!("different_prompt")),
        "{body}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(entries(&serve, &id).len(), before);
}

#[test]
fn a_turn_that_ended_without_an_answer_is_not_asked_again_under_its_id() {
    let (base, calls) = counting_mock(common::Gate::new());
    let serve = Serve::spawn(&base);
    let id = new_session(&serve);
    let (code, body) = submit(
        &serve,
        &id,
        json!({"text": "FAIL please", "request_id": "bad-1"}),
    );
    assert_eq!(
        (code, body["stopReason"].as_str()),
        (200, Some("refusal")),
        "{body}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let (code, body) = submit(
        &serve,
        &id,
        json!({"text": "FAIL please", "request_id": "bad-1"}),
    );
    assert_eq!(
        (code, &body["reason"]),
        (409, &json!("no_answer")),
        "{body}"
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "the retry did not reach the model"
    );
}

#[test]
fn a_prompt_without_the_field_behaves_as_before() {
    let (base, calls) = counting_mock(common::Gate::new());
    let serve = Serve::spawn(&base);
    let id = new_session(&serve);
    for n in 1..=2 {
        let (code, body) = submit(&serve, &id, json!({"text": "same text"}));
        assert_eq!(code, 200, "{body}");
        assert_eq!(body["text"], format!("answer {n}"));
        assert!(
            body.get("duplicate").is_none() && body.get("entry").is_none(),
            "{body}"
        );
    }
    // `null` is the same as absent.
    let (code, body) = submit(
        &serve,
        &id,
        json!({"text": "same text", "request_id": null}),
    );
    assert_eq!(
        (code, body["text"].as_str()),
        (200, Some("answer 3")),
        "{body}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert!(entries(&serve, &id)
        .iter()
        .all(|e| e["payload"].get("request_id").is_none()));
}

#[test]
fn a_request_id_of_the_wrong_shape_is_a_400_before_anything_runs() {
    let (base, calls) = counting_mock(common::Gate::new());
    let serve = Serve::spawn(&base);
    let id = new_session(&serve);
    let too_long = "x".repeat(129);
    let bad = [
        json!(""),
        json!(too_long),
        json!("has space"),
        json!("slash/id"),
        json!("é"),
        json!(7),
        json!(["a"]),
    ];
    for request_id in bad {
        let (code, body) = submit(&serve, &id, json!({"text": "hi", "request_id": request_id}));
        assert_eq!(code, 400, "{request_id}: {body}");
        assert!(
            body["error"].as_str().unwrap().contains("request_id"),
            "{body}"
        );
    }
    // An id that looks like a secret is stored masked and could not be found
    // again, so it is refused too (a retry would run the turn twice).
    let secret_shaped = ["ghp", "_aB3dE5gH7jK9mN1pQ3rS5tU7vW9xY1zA3bC5"].concat();
    let (code, body) = submit(
        &serve,
        &id,
        json!({"text": "hi", "request_id": secret_shaped}),
    );
    assert_eq!(code, 400, "{body}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(entries(&serve, &id)
        .iter()
        .all(|e| e["payload"]["role"] != "user"));
    // The longest id and every allowed character are accepted.
    for request_id in ["x".repeat(128), "Az09._:-".to_string()] {
        let (code, body) = submit(&serve, &id, json!({"text": "hi", "request_id": request_id}));
        assert_eq!(code, 200, "{request_id}: {body}");
    }
}

#[test]
fn info_names_the_feature() {
    let (base, _) = counting_mock(common::Gate::new());
    let serve = Serve::spawn(&base);
    let (code, info) = serve.http("GET", "/info", None);
    assert_eq!(code, 200, "{info}");
    assert!(
        info["features"]
            .as_array()
            .unwrap()
            .contains(&json!("prompt.request_id")),
        "{info}"
    );
}
