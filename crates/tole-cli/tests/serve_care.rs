//! `POST /sessions/{id}/care` on the REAL `tole serve`: a session can be made
//! stricter than its owner's config left it and never looser, the change takes
//! effect at the next tool call, survives a restart through the log, and no body or
//! id makes the route do anything else.

#![cfg(feature = "shell-tools")]

use serde_json::{json, Value};

mod common;
mod serve_harness;
use serve_harness::{new_session, spawn_mock, spawn_mock_gated, Serve};

fn care(serve: &Serve, id: &str, body: &str) -> (u16, Value) {
    serve.http("POST", &format!("/sessions/{id}/care"), Some(body))
}

fn level(serve: &Serve, id: &str) -> Value {
    let (code, status) = serve.http("GET", &format!("/sessions/{id}/status"), None);
    assert_eq!(code, 200, "{status}");
    status["care"].clone()
}

/// A prompt that makes the mock ask for `write_file`; the answer's `stopReason`.
fn write_prompt(serve: &Serve, id: &str) -> Value {
    let (code, body) = serve.http(
        "POST",
        &format!("/sessions/{id}/prompt"),
        Some(&json!({"text": "TOOL_MISSION write it"}).to_string()),
    );
    assert_eq!(code, 200, "{body}");
    body
}

fn written(serve: &Serve) -> bool {
    serve.dir.join("approved.txt").exists()
}

fn log_lines(serve: &Serve, id: &str) -> usize {
    std::fs::read_to_string(serve.session_file(id))
        .unwrap()
        .lines()
        .count()
}

/// The allow list the owner gave (`--allow write_file`) lets a write run unasked;
/// after the task is made `ask_first` the same write asks, in the same serve, and
/// a task that was not touched still runs it. Only the asked task changed.
#[test]
fn ask_first_makes_the_next_write_ask_where_the_config_let_it_run() {
    let serve = Serve::spawn_with_args(&spawn_mock(0), &["--allow", "write_file"]);
    let (strict, loose) = (new_session(&serve), new_session(&serve));
    assert_eq!(level(&serve, &strict), json!("configured"));
    let (code, body) = care(&serve, &strict, r#"{"care":"ask_first"}"#);
    assert_eq!(code, 200, "{body}");
    assert_eq!(body["care"], "ask_first");
    assert_eq!(body["changed"], true);
    assert_eq!(level(&serve, &strict), json!("ask_first"));

    let stop = write_prompt(&serve, &strict);
    assert_eq!(stop["stopReason"], "approval_required", "{stop}");
    assert!(!written(&serve), "the write ran without asking");
    let (_, list) = serve.http("GET", "/approvals", None);
    assert_eq!(list["approvals"][0]["tool"], "write_file", "{list}");

    // The task nobody touched keeps what the owner's config gives it.
    assert_eq!(level(&serve, &loose), json!("configured"));
    let done = write_prompt(&serve, &loose);
    assert_ne!(done["stopReason"], "approval_required", "{done}");
    assert!(
        written(&serve),
        "the owner's allow list no longer applies to an untouched task"
    );
}

/// Every looser request is refused with a reason that names the current level,
/// and changes nothing: not the level, not the log.
#[test]
fn a_looser_request_is_refused_and_changes_nothing() {
    let serve = Serve::spawn_with_args(&spawn_mock(0), &["--allow", "write_file"]);
    let id = new_session(&serve);
    assert_eq!(care(&serve, &id, r#"{"care":"ask_first"}"#).0, 200);
    let lines = log_lines(&serve, &id);

    let (code, body) = care(&serve, &id, r#"{"care":"configured"}"#);
    assert_eq!(code, 409, "{body}");
    assert_eq!(body["care"], "ask_first");
    assert!(
        body["error"].as_str().unwrap().contains("only tightens"),
        "{body}"
    );
    assert_eq!(level(&serve, &id), json!("ask_first"));
    assert_eq!(log_lines(&serve, &id), lines, "a refusal wrote to the log");

    // The same level again is a no-op that writes nothing.
    let (code, body) = care(&serve, &id, r#"{"care":"ask_first"}"#);
    assert_eq!((code, &body["changed"]), (200, &json!(false)), "{body}");
    assert_eq!(log_lines(&serve, &id), lines);
    // It still asks for the write.
    assert_eq!(write_prompt(&serve, &id)["stopReason"], "approval_required");
    assert!(!written(&serve));
}

/// `look_only` is plan mode: chosen when the task starts. A task that did not
/// start that way cannot become one; one that did is refused every other level.
#[test]
fn look_only_is_a_starting_level_and_the_strictest() {
    let serve = Serve::spawn_with_args(&spawn_mock(0), &[]);
    let id = new_session(&serve);
    let (code, body) = care(&serve, &id, r#"{"care":"look_only"}"#);
    assert_eq!(code, 409, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("chosen when a task starts"),
        "{body}"
    );
    assert_eq!(level(&serve, &id), json!("configured"));

    let plan = Serve::spawn_with_args(&spawn_mock(0), &["--plan-mode"]);
    let id = new_session(&plan);
    assert_eq!(level(&plan, &id), json!("look_only"));
    for word in ["configured", "ask_first"] {
        let (code, body) = care(&plan, &id, &json!({"care": word}).to_string());
        assert_eq!(code, 409, "{word}: {body}");
        assert_eq!(body["care"], "look_only");
    }
    let (code, body) = care(&plan, &id, r#"{"care":"look_only"}"#);
    assert_eq!((code, &body["changed"]), (200, &json!(false)), "{body}");
    // A session made look-only for itself, on a serve that is not.
    let (code, made) = serve.http("POST", "/sessions", Some(r#"{"plan_mode":true}"#));
    assert_eq!(code, 200, "{made}");
    let id = made["sessionId"].as_str().unwrap();
    assert_eq!(level(&serve, id), json!("look_only"));
    assert_eq!(care(&serve, id, r#"{"care":"ask_first"}"#).0, 409);
}

/// A body or an id that is not exactly what the route takes is refused, and
/// afterwards the level is where it was.
#[test]
fn a_hostile_body_or_id_is_refused_and_the_level_stays() {
    let serve = Serve::spawn_with_args(&spawn_mock(0), &["--allow", "write_file"]);
    let id = new_session(&serve);
    let lines = log_lines(&serve, &id);
    let long = format!(r#"{{"care":"ask_first","pad":"{}"}}"#, "x".repeat(300));
    let cases: Vec<(String, u16)> = vec![
        ("".into(), 400),
        ("null".into(), 400),
        ("[]".into(), 400),
        ("\"ask_first\"".into(), 400),
        ("{".into(), 400),
        ("{}".into(), 400),
        (r#"{"care":1}"#.into(), 400),
        (r#"{"care":null}"#.into(), 400),
        (r#"{"care":["ask_first"]}"#.into(), 400),
        (r#"{"care":"ASK_FIRST"}"#.into(), 400),
        (r#"{"care":" ask_first"}"#.into(), 400),
        (r#"{"care":"ask_first\u0000"}"#.into(), 400),
        (r#"{"care":"just_do_it"}"#.into(), 400),
        (r#"{"care":"ask_first","allow":["*"]}"#.into(), 400),
        (
            r#"{"care":"ask_first","care":"configured","x":1}"#.into(),
            400,
        ),
        (r#"{"level":"ask_first"}"#.into(), 400),
        (long, 413),
    ];
    for (body, want) in &cases {
        let (code, answer) = care(&serve, &id, body);
        assert_eq!(code, *want, "{body:?}: {answer}");
        assert!(
            !answer.to_string().contains("just_do_it"),
            "the word was echoed: {answer}"
        );
    }
    assert_eq!(level(&serve, &id), json!("configured"));
    assert_eq!(
        log_lines(&serve, &id),
        lines,
        "a refused body wrote to the log"
    );

    // Ids that name no session: wrong shape, path tricks, escapes, control bytes, a huge one.
    let huge = "a".repeat(5000);
    for bad in [
        "nope",
        "..",
        "..%2Fetc",
        "%2e%2e",
        "a%2Fb",
        "%00",
        "a%0Ab",
        "%ZZ",
        "%C3%28",
        &huge,
        "s-1;ask_first",
    ] {
        let (code, answer) = care(&serve, bad, r#"{"care":"ask_first"}"#);
        assert!(matches!(code, 400 | 404), "{bad:?}: {code} {answer}");
    }
    assert_eq!(level(&serve, &id), json!("configured"));
    // Other methods are not the route.
    for method in ["GET", "PUT", "DELETE"] {
        let (code, _) = serve.http(method, &format!("/sessions/{id}/care"), Some("{}"));
        assert!(matches!(code, 404 | 405), "{method}: {code}");
    }
    assert_eq!(level(&serve, &id), json!("configured"));
}

/// The change is in the log, so a restart that resumes the task finds it: the
/// task is still `ask_first` and still asks, and a task that was never touched
/// resumes as `configured` (an old log has no entry).
#[test]
fn the_level_survives_a_restart_through_the_log() {
    let base = spawn_mock(0);
    let mut first = Serve::spawn_with_args(&base, &["--allow", "write_file"]);
    let (strict, loose) = (new_session(&first), new_session(&first));
    assert_eq!(care(&first, &strict, r#"{"care":"ask_first"}"#).0, 200);
    let text = std::fs::read_to_string(first.session_file(&strict)).unwrap();
    assert!(
        text.contains(r#""key":"care""#),
        "the log does not record it"
    );
    let dir = first.dir.clone();
    first.own_dir = false;
    first.kill();
    drop(first);

    let second = Serve::spawn_in_env_args(&base, dir, true, &[], &["--allow", "write_file"]);
    for id in [&strict, &loose] {
        let (code, body) = second.http(
            "POST",
            "/sessions",
            Some(&json!({"resume": id}).to_string()),
        );
        assert_eq!(code, 200, "{body}");
    }
    assert_eq!(level(&second, &strict), json!("ask_first"));
    assert_eq!(level(&second, &loose), json!("configured"));
    assert_eq!(
        write_prompt(&second, &strict)["stopReason"],
        "approval_required"
    );
    assert!(!written(&second));
    // And it still cannot be loosened after the resume.
    assert_eq!(care(&second, &strict, r#"{"care":"configured"}"#).0, 409);
    assert_ne!(
        write_prompt(&second, &loose)["stopReason"],
        "approval_required"
    );
    assert!(written(&second));
}

/// A request made while a turn runs is a `409` that changes nothing; once the
/// turn is over the same request is accepted.
#[test]
fn a_request_during_a_turn_is_refused_and_works_after_it() {
    let gate = common::Gate::new();
    let base = spawn_mock_gated(0, vec![("GATEME", gate.clone())]);
    let serve = Serve::spawn_with_args(&base, &["--allow", "write_file"]);
    let id = new_session(&serve);
    std::thread::scope(|s| {
        let turn = s.spawn(|| {
            serve.http(
                "POST",
                &format!("/sessions/{id}/prompt"),
                Some(&json!({"text": "GATEME please"}).to_string()),
            )
        });
        gate.wait_entered();
        let (code, body) = care(&serve, &id, r#"{"care":"ask_first"}"#);
        assert_eq!(code, 409, "{body}");
        gate.open();
        assert_eq!(turn.join().unwrap().0, 200);
    });
    common::wait_until(common::WAIT, "the turn to settle", || {
        serve.http("GET", &format!("/sessions/{id}/status"), None).1["busy"] != json!(true)
    });
    // The refused request changed nothing: the level is still the baseline.
    assert_eq!(level(&serve, &id), json!("configured"));
    assert_eq!(care(&serve, &id, r#"{"care":"ask_first"}"#).0, 200);
}

/// Two requests for the same level released together through the real route:
/// both are answered `200`, exactly one of them moved the level, and the log got
/// exactly one record. (A barrier releases them; nothing here depends on timing.)
#[test]
fn two_concurrent_requests_record_one_change() {
    let serve = Serve::spawn_with_args(&spawn_mock(0), &["--allow", "write_file"]);
    let id = new_session(&serve);
    let lines = log_lines(&serve, &id);
    let barrier = std::sync::Barrier::new(2);
    let answers: Vec<(u16, Value)> = std::thread::scope(|s| {
        let both: Vec<_> = (0..2)
            .map(|_| {
                s.spawn(|| {
                    barrier.wait();
                    care(&serve, &id, r#"{"care":"ask_first"}"#)
                })
            })
            .collect();
        both.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for (code, body) in &answers {
        // A request that met the other one's write is told to try again (409:
        // the session was busy for that instant) or is answered; none is a 5xx.
        assert!(matches!(code, 200 | 409), "{code} {body}");
    }
    let moved = answers
        .iter()
        .filter(|(_, b)| b["changed"] == json!(true))
        .count();
    assert_eq!(moved, 1, "{answers:?}");
    assert_eq!(level(&serve, &id), json!("ask_first"));
    assert_eq!(log_lines(&serve, &id), lines + 1, "one record");
}

/// A fork of a tightened task asks too: it resumes at the floor of its source.
#[test]
fn a_fork_of_a_tightened_task_resumes_tightened() {
    let serve = Serve::spawn_with_args(&spawn_mock(0), &["--allow", "write_file"]);
    let id = new_session(&serve);
    // A settled answer to fork from.
    let (code, body) = serve.http(
        "POST",
        &format!("/sessions/{id}/prompt"),
        Some(&json!({"text": "hello"}).to_string()),
    );
    assert_eq!(code, 200, "{body}");
    assert_eq!(care(&serve, &id, r#"{"care":"ask_first"}"#).0, 200);
    let (code, forked) = serve.http("POST", &format!("/sessions/{id}/fork"), Some("{}"));
    assert_eq!(code, 200, "{forked}");
    let fork_id = forked["id"].as_str().unwrap();
    let (code, opened) = serve.http(
        "POST",
        "/sessions",
        Some(&json!({"resume": fork_id}).to_string()),
    );
    assert_eq!(code, 200, "{opened}");
    assert_eq!(level(&serve, fork_id), json!("ask_first"));
}

/// The typed client reaches the route and reads the level back from the status.
#[test]
fn the_typed_client_tightens_and_reads_the_level_back() {
    use tole_client::{CareRequest, Client, Error, CARE_ASK_FIRST, CARE_CONFIGURED};
    let serve = Serve::spawn_with_args(&spawn_mock(0), &["--allow", "write_file"]);
    let id = new_session(&serve);
    let url = format!("http://127.0.0.1:{}", serve.port);
    let client = Client::connect_tcp(&url, Some("t0ken".into()), false).unwrap();
    assert_eq!(
        client.status(&id).unwrap().care.as_deref(),
        Some(CARE_CONFIGURED)
    );
    let reply = client
        .set_care(&id, &CareRequest::new(CARE_ASK_FIRST))
        .unwrap();
    assert_eq!((reply.care.as_str(), reply.changed), (CARE_ASK_FIRST, true));
    assert_eq!(
        client.status(&id).unwrap().care.as_deref(),
        Some(CARE_ASK_FIRST)
    );
    let refused = client
        .set_care(&id, &CareRequest::new(CARE_CONFIGURED))
        .unwrap_err();
    assert!(
        matches!(refused, Error::Status { status: 409, .. }),
        "{refused:?}"
    );
    assert_eq!(
        client.status(&id).unwrap().care.as_deref(),
        Some(CARE_ASK_FIRST)
    );
}
