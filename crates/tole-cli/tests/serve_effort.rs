//! #1484: `POST /sessions/{id}/effort` end to end against the REAL `tole serve`
//! (the route is #574; the writers are the TUI's own). Pinned here: the
//! status shows the level, `null` clears it, a bad level is a 400 that names the
//! accepted levels, an unknown session is a 404, the token is required, and the
//! level is a durable register: it is still set after the process is killed and
//! the session is resumed by a new one.

// Spawns the real `tole serve` binary (`shell-tools` feature, #349).
#![cfg(all(unix, feature = "shell-tools"))]

use serde_json::{json, Value};

mod common;
mod serve_harness;
use serve_harness::{new_session, prompt, spawn_mock, Serve};

fn status_effort(serve: &Serve, id: &str) -> Value {
    let (code, st) = serve.http("GET", &format!("/sessions/{id}/status"), None);
    assert_eq!(code, 200, "{st}");
    st["effort"].clone()
}

/// The route refuses with a 409 while the session's storage lock is held, and the
/// detached context-window lookup that follows a prompt or a resume holds it
/// briefly. Retry only that 409, a bounded number of times, so a write never
/// depends on that thread's timing; any other answer is returned as it is.
fn set(serve: &Serve, id: &str, body: &str) -> (u16, Value) {
    let mut answer = (0, Value::Null);
    for _ in 0..100 {
        answer = serve.http("POST", &format!("/sessions/{id}/effort"), Some(body));
        if answer.0 != 409 {
            return answer;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    answer
}

#[test]
fn a_level_is_set_shown_in_the_status_and_cleared_by_null() {
    let serve = Serve::spawn(&spawn_mock(0));
    let id = new_session(&serve);
    assert_eq!(status_effort(&serve, &id), Value::Null);

    for (given, canonical) in [("high", "high"), (" Low ", "low"), ("medium", "medium")] {
        let (code, v) = set(&serve, &id, &json!({"effort": given}).to_string());
        assert_eq!((code, v), (200, json!({"id": id, "effort": canonical})));
        assert_eq!(status_effort(&serve, &id), json!(canonical));
    }
    let (code, v) = set(&serve, &id, r#"{"effort":null}"#);
    assert_eq!((code, v), (200, json!({"id": id, "effort": null})));
    assert_eq!(status_effort(&serve, &id), Value::Null);
}

#[test]
fn a_bad_level_is_a_400_that_names_the_levels_and_changes_nothing() {
    let serve = Serve::spawn(&spawn_mock(0));
    let id = new_session(&serve);
    assert_eq!(set(&serve, &id, r#"{"effort":"low"}"#).0, 200);

    let (code, v) = set(&serve, &id, r#"{"effort":"turbo"}"#);
    assert_eq!(code, 400, "{v}");
    let msg = v["error"].as_str().unwrap();
    for level in tole_core::openai::REASONING_EFFORTS {
        assert!(msg.contains(level), "{msg}");
    }
    // The key is `effort`: a body that spells it otherwise is refused, not guessed.
    let (code, v) = set(&serve, &id, r#"{"level":"high"}"#);
    assert_eq!(code, 400, "{v}");
    assert!(v["error"].as_str().unwrap().contains("effort"), "{v}");
    assert_eq!(set(&serve, &id, "not json").0, 400);
    assert_eq!(set(&serve, &id, r#"{"effort":3}"#).0, 400);
    assert_eq!(status_effort(&serve, &id), json!("low"));
}

#[test]
fn an_unknown_session_is_a_404_and_the_token_is_required() {
    let serve = Serve::spawn(&spawn_mock(0));
    let id = new_session(&serve);
    let (code, v) = serve.http("POST", "/sessions/nope/effort", Some(r#"{"effort":"low"}"#));
    assert_eq!(code, 404, "{v}");

    let path = format!("/sessions/{id}/effort");
    let (code, _) = serve.http_with("POST", &path, false, Some(r#"{"effort":"high"}"#));
    assert_eq!(code, 401);
    assert_eq!(
        status_effort(&serve, &id),
        Value::Null,
        "nothing was written"
    );
}

#[test]
fn the_level_survives_a_killed_server_and_a_resume() {
    let base = spawn_mock(0);
    let mut first = Serve::spawn(&base);
    let id = new_session(&first);
    assert_eq!(set(&first, &id, r#"{"effort":"high"}"#).0, 200);
    prompt(&first, &id, "hello");
    first.kill();

    let second = Serve::spawn_in(&base, first.dir.clone(), false);
    let (code, v) = second.http(
        "POST",
        "/sessions",
        Some(&json!({"resume": id}).to_string()),
    );
    assert_eq!(code, 200, "{v}");
    assert_eq!(status_effort(&second, &id), json!("high"));

    // Clearing is durable too: a third server over the same files, after
    // the second one is gone, finds no level.
    assert_eq!(set(&second, &id, r#"{"effort":null}"#).0, 200);
    assert_eq!(status_effort(&second, &id), Value::Null);
    drop(second);
    let third = Serve::spawn_in(&base, first.dir.clone(), false);
    let (code, v) = third.http(
        "POST",
        "/sessions",
        Some(&json!({"resume": id}).to_string()),
    );
    assert_eq!(code, 200, "{v}");
    assert_eq!(status_effort(&third, &id), Value::Null);
}
