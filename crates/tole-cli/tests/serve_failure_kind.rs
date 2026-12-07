//! The typed cause of a failed turn over the REAL serve face: the optional
//! `failure_kind` key of the durable `provider failed` error entry, as the
//! entries route and the event stream carry it. (The `problem` of the prompt
//! answer is covered next to the other problems, in `serve_approval_required`.)

// Spawns the real `tole serve` binary (`shell-tools` feature, #349).
#![cfg(feature = "shell-tools")]

use serde_json::{json, Value};
use std::time::Duration;

mod common;
mod serve_harness;
use serve_harness::{new_session, spawn_mock, Serve, Sse};

fn is_provider_failure(e: &Value) -> bool {
    e["type"] == "error" && e["payload"]["error"] == "provider failed"
}

#[test]
fn the_entries_route_and_the_stream_carry_the_kind_of_a_failed_turn() {
    let serve = Serve::spawn(&spawn_mock(0));
    let id = new_session(&serve);
    let (code, answer) = serve.http(
        "POST",
        &format!("/sessions/{id}/prompt"),
        Some(&json!({"text": "PROVIDER_FAIL go"}).to_string()),
    );
    assert_eq!(code, 200, "{answer}");

    // The mock refuses the request with HTTP 400.
    let (code, page) = serve.http("GET", &format!("/sessions/{id}/entries"), None);
    assert_eq!(code, 200, "{page}");
    let entries = page["entries"].as_array().unwrap();
    let failure = entries
        .iter()
        .find(|e| is_provider_failure(e))
        .expect("the error entry");
    assert_eq!(
        failure["payload"]["failure_kind"], "bad_request",
        "{failure}"
    );
    assert!(failure["payload"]["detail"]
        .as_str()
        .unwrap()
        .contains("400"));

    // The live stream replays the same entry, key included.
    let sse = Sse::open(&serve, &format!("/sessions/{id}/events"), "", true).unwrap();
    let frames = sse.until(Duration::from_secs(15), |f| f.event == "ready");
    let framed = frames
        .iter()
        .find(|f| f.event == "entry" && is_provider_failure(&f.data))
        .expect("the error entry on the stream");
    assert_eq!(framed.data["payload"]["failure_kind"], "bad_request");
    assert_eq!(framed.data, *failure, "the frame is the entry as stored");
}
