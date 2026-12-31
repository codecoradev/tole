//! #995 on the serve face: the routes with auto mode off and on, the opt-in and the
//! opt-out, and one approval that the reviewer decides, from the prompt to the edited file.

use super::*;
use crate::serve::route;
use crate::serve::tests::support::{open_session, test_state};
use crate::test_dir::{wait_until, TestDir};
use std::io::{Read, Write};
use std::sync::Mutex;
use tole_cli::approvals::auto::AutoClass;
use tole_cli::approvals::ApprovalStatus;

#[path = "serve_auto_restart_tests.rs"]
mod restart_tests;

const PROFILES: &str = "[profiles.on]\nallow = [\"todo_write\"]\n\
    [profiles.on.models]\nstandard = \"session-m\"\nadvisor = \"judge-m\"\n\
    [profiles.on.approvals_auto]\nenabled = true\n\
    [profiles.plain.models]\nstandard = \"session-m\"\n";

/// A state with the two profiles over a scratch workspace.
fn state(base: &TestDir) -> State {
    std::fs::create_dir_all(base.join("ws/docs")).unwrap();
    std::fs::create_dir_all(base.join("sessions")).unwrap();
    std::fs::write(base.join("ws/docs/a.md"), "teh text\n").unwrap();
    std::fs::write(base.join("ws/docs/n.md"), "teh text\n").unwrap();
    std::fs::write(base.join("user.toml"), PROFILES).unwrap();
    let mut s = test_state(base.join("ws"), base.join("sessions"));
    s.profiles.config = Some(base.join("user.toml"));
    s
}

/// A mode with the class released, which no shipped policy does.
fn install(s: &State, after: Duration) {
    s.approvals.install_auto(AutoMode::new(AutoPolicy {
        after,
        judge_timeout: Duration::from_secs(20),
        model: None,
        paths: vec!["docs/**/*.md".into()],
        classes: vec![AutoClass::WorkspaceEdit],
        max_per_session: 10,
        max_per_hour: 30,
    }));
}

fn post(s: &State, path: &str, body: Value) -> (u16, Value) {
    route(s, "POST", path, &body.to_string())
}

fn log_of(base: &TestDir, id: &str) -> String {
    std::fs::read_to_string(base.join(format!("sessions/{id}.jsonl"))).unwrap()
}

/// Would the reviewer look at an eligible call of session `id`? Asks its approver.
fn auto_on(s: &State, id: &str) -> bool {
    auto_on_for(s, id, "docs/a.md")
}

fn auto_on_for(s: &State, id: &str, path: &str) -> bool {
    let input = json!({"path": path, "old_hash": "0", "old_text": "teh",
                       "new_text": id});
    let st = lock_sessions(&s.sessions).get(id).cloned().unwrap();
    st.registry.decide("edit_file", &input).unwrap();
    let rows = s.approvals.list(Some(id));
    let row = tole_cli::approvals::approval_json(rows.last().unwrap());
    row.get("autoResolvesAtMs").is_some()
}

/// With auto mode off the switch route does not exist, the request field is an
/// unknown field, and neither the log nor an answer has a new word.
#[test]
fn off_serve_answers_and_records_what_it_always_did() {
    let base = TestDir::new("tole-serve-auto-off");
    let s = state(&base);
    let (status, v) = post(&s, "/approvals/auto", json!({"enabled": false}));
    assert_eq!((status, v), (404, json!({"error": "not found"})));
    for asked in [json!(true), json!(false), json!("x")] {
        let body = json!({"profile": "on", "approval_auto": asked});
        let (status, v) = post(&s, "/sessions", body);
        assert_eq!(status, 200, "{v}");
        let id = v["sessionId"].as_str().unwrap();
        assert!(!log_of(&base, id).contains("approval_auto"));
        assert!(!auto_on(&s, id));
    }
    let row = s.approvals.list(None).remove(0);
    let path = format!("/approvals/{}/decision", row.id);
    let (status, v) = post(&s, &path, json!({"decision": "deny"}));
    assert_eq!(
        (status, &v),
        (200, &json!({"id": row.id, "status": "denied"}))
    );
    let (status, v) = post(&s, &path, json!({"decision": "allow"}));
    let same = json!({"error": "approval already denied", "id": row.id, "status": "denied"});
    assert_eq!((status, v), (409, same));
    let log = log_of(&base, &row.session_id);
    assert!(log.contains(&format!("approval_{}", row.id)));
    assert!(!log.contains("\"source\""), "{log}");
}

/// A policy comes from the user config alone and needs a profile: without one
/// nothing is installed and no thread exists.
#[test]
fn start_does_nothing_unless_the_config_and_a_profile_say_so() {
    let base = TestDir::new("tole-serve-auto-start");
    let s = Arc::new(state(&base));
    let stop = Arc::new(AtomicBool::new(true));
    let table = "[approvals.auto]\nenabled = true\n";
    for src in ["", table, &format!("{table}\n[profiles.on]\n")] {
        let cfg = tole_cli::config::parse(src, Path::new("c")).unwrap();
        assert!(
            start(&s, &cfg, &Default::default(), &stop).is_none(),
            "{src}"
        );
        assert!(s.approvals.auto_mode().is_none());
    }
    let cfg = tole_cli::config::parse(&format!("{table}{PROFILES}"), Path::new("c")).unwrap();
    // Without a profile source (`--no-config`, which serve refuses) no policy either.
    let mut bare = state(&base);
    bare.profiles.config = None;
    let bare = Arc::new(bare);
    assert!(start(&bare, &cfg, &Default::default(), &stop).is_none());
    assert!(bare.approvals.auto_mode().is_none());
    let t = start(&s, &cfg, &Default::default(), &stop).expect("on");
    t.join().unwrap();
    let mode = s.approvals.auto_mode().unwrap();
    assert!(mode.policy.classes.is_empty(), "no class is released");
}

#[test]
fn a_request_only_turns_it_off_and_a_resume_keeps_it_off() {
    let base = TestDir::new("tole-serve-auto-optout");
    let s = state(&base);
    install(&s, Duration::from_secs(600));
    for refused in [json!(true), json!("false"), json!(0)] {
        let body = json!({"profile": "on", "approval_auto": refused});
        assert_eq!(post(&s, "/sessions", body).0, 400);
    }
    let open = |body: Value| {
        let (status, v) = post(&s, "/sessions", body);
        assert_eq!(status, 200, "{v}");
        v["sessionId"].as_str().unwrap().to_string()
    };
    // The profile's opt-in is needed: none, or another profile, is not enough.
    let on = open(json!({"profile": "on"}));
    assert!(auto_on(&s, &on));
    assert!(!auto_on(&s, &open(json!({"profile": "plain"}))));
    let bare = open_session(&s, &base.join("ws"));
    assert!(!auto_on(&s, &bare));
    let off = open(json!({"profile": "on", "approval_auto": false}));
    assert!(!auto_on(&s, &off));
    // A live session is not changed by a resume; a reopened one stays off.
    let live = json!({"resume": on, "approval_auto": false});
    assert_eq!(post(&s, "/sessions", live).0, 409);
    *lock_sessions(&s.sessions) = Default::default();
    assert_eq!(open(json!({"resume": off})), off);
    assert!(!auto_on(&s, &off), "the log says off");
}

#[test]
fn the_switch_only_turns_off_and_a_late_person_hears_who_decided() {
    let base = TestDir::new("tole-serve-auto-switch");
    let s = state(&base);
    install(&s, Duration::ZERO);
    let (_, v) = post(&s, "/sessions", json!({"profile": "on"}));
    let id = v["sessionId"].as_str().unwrap();
    assert!(auto_on(&s, id));
    let job = s.approvals.claim_due().remove(0);
    assert!(s.approvals.claim_commit(&job.id));
    let path = format!("/approvals/{}/decision", job.id);
    let (status, v) = post(&s, &path, json!({"decision": "deny"}));
    assert_eq!(status, 409, "{v}");
    assert_eq!(v["status"], "pending");
    use tole_cli::approvals::auto::AutoReason;
    s.approvals.finish_auto(&job.id, Err(AutoReason::Refused));
    for word in ["allow", "deny"] {
        let (status, v) = post(&s, &path, json!({"decision": word}));
        assert_eq!(status, 409, "{v}");
        assert_eq!(
            (&v["decidedBy"], &v["status"]),
            (&json!("auto"), &json!("denied"))
        );
    }
    let wrong = [
        json!({"enabled": true}),
        json!({}),
        json!({"enabled": false, "x": 1}),
        json!([]),
    ];
    for body in wrong {
        assert_eq!(post(&s, "/approvals/auto", body).0, 400);
    }
    let (status, v) = post(&s, "/approvals/auto", json!({"enabled": false}));
    assert_eq!((status, v), (200, json!({"enabled": false})));
    assert!(!auto_on(&s, id), "off for a running session too");
    // A person's audit names its source next to automatic ones.
    let last = s.approvals.list(None).pop().unwrap().id;
    post(
        &s,
        &format!("/approvals/{last}/decision"),
        json!({"decision": "deny"}),
    );
    assert!(log_of(&base, id).contains("\"human\""));
}

/// Answers the session's model with one edit and then text, and the judge with
/// `verdict`; keeps every request body.
fn provider(verdict: &'static str, args: String) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let bodies = Arc::clone(&seen);
    std::thread::spawn(move || {
        for mut c in listener.incoming().flatten() {
            let (mut buf, mut chunk) = (Vec::new(), [0u8; 16384]);
            let body = loop {
                let n = c.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                let end = buf.windows(4).position(|w| w == b"\r\n\r\n");
                let parsed = end.and_then(|p| serde_json::from_slice(&buf[p + 4..]).ok());
                if parsed.is_some() || n == 0 {
                    break parsed.unwrap_or(Value::Null);
                }
            };
            let after_tool = body["messages"]
                .as_array()
                .is_some_and(|m| m.iter().any(|m| m["role"] == "tool"));
            let message = if body["model"] == "judge-m" {
                json!({"role": "assistant", "content": verdict})
            } else if after_tool {
                json!({"role": "assistant", "content": "done"})
            } else {
                json!({"role": "assistant", "content": null, "tool_calls": [{"id": "c1",
                    "type": "function", "function": {"name": "edit_file", "arguments": args}}]})
            };
            bodies.lock().unwrap().push(body);
            let out = json!({"choices": [{"index": 0, "message": message}],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}})
            .to_string();
            let _ = write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{out}",
                out.len()
            );
        }
    });
    (url, seen)
}

const CHILD: &str = "TOLE_TEST_AUTO_FLOW";
const CANARY: &str = "canary-value-7f3a91c2";

/// The provider settings are the process's, so the flow runs in a child of this
/// test binary with its own environment and home.
#[test]
fn an_unanswered_edit_is_reviewed_applied_and_recorded() {
    if std::env::var_os(CHILD).is_some() {
        return flow();
    }
    let base = TestDir::new("tole-serve-auto-flow");
    let args = json!({"path": "docs/a.md", "old_hash":
        tole_core::file_tools::content_hash("teh text\n"), "old_text": "teh", "new_text": "the"});
    let verdict = r#"{"verdict":"allow","confidence":"high","reason":"canary-value-7f3a91c2"}"#;
    let (url, seen) = provider(verdict, args.to_string());
    let name = "serve::auto::tests::an_unanswered_edit_is_reviewed_applied_and_recorded";
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env(CHILD, base.path())
        .env("CODECORA_HOME", base.join("home"))
        .env("TOLE_BASE_URL", url)
        .env("TOLE_MODEL", "session-m")
        .env("TOLE_API_KEY", "sk-test-auto-flow")
        .env("TOLE_STREAM", "0")
        .env("FLOW_CANARY_TOKEN", CANARY)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(text.contains("flow finished"), "the child ran: {text}");
    assert!(!text.contains(CANARY), "stderr: {text}");
    let seen = seen.lock().unwrap();
    let judge: Vec<&Value> = seen.iter().filter(|b| b["model"] == "judge-m").collect();
    assert_eq!(judge.len(), 1, "asked once: {seen:?}");
    // The judge's request: the compiled prompt, one fenced message, no tools and
    // nothing of the session.
    let keys: Vec<&String> = judge[0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["max_tokens", "messages", "model"], "{judge:?}");
    let m = judge[0]["messages"].as_array().unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(m[0]["content"], judge::POLICY_PROMPT);
    let asked = m[1]["content"].as_str().unwrap();
    assert!(asked.contains("\"new_text\":\"the\"") && asked.contains("docs/a.md"));
    assert!(!asked.contains("PROMPT-OF-THE-USER") && !asked.contains(CANARY));
}

fn flow() {
    let base = TestDir::new("tole-serve-auto-flow-child");
    let s = Arc::new(state(&base));
    install(&s, Duration::from_millis(300));
    let stop = Arc::new(AtomicBool::new(false));
    let host = Arc::new(Host(Arc::downgrade(&s)));
    let tick = Duration::from_millis(20);
    let timer = worker::spawn(Arc::clone(&s.approvals), host, Arc::clone(&stop), tick);
    let (_, v) = post(&s, "/sessions", json!({"profile": "on"}));
    let id = v["sessionId"].as_str().expect("a session").to_string();
    let text = format!("PROMPT-OF-THE-USER {CANARY}");
    let (_, v) = post(&s, &format!("/sessions/{id}/prompt"), json!({"text": text}));
    assert_eq!(v["stopReason"], "approval_required", "{v}");
    assert!(v["approval"]["autoResolvesAtMs"].is_u64(), "{v}");
    let file = base.join("ws/docs/a.md");
    wait_until(Duration::from_secs(60), "the resumed edit", || {
        std::fs::read_to_string(&file).unwrap() == "the text\n"
    });
    wait_until(Duration::from_secs(60), "the turn's end", || {
        log_of(&base, &id).contains("done")
    });
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    timer.join().unwrap();
    let rows = s.approvals.list(None);
    assert_eq!(rows.len(), 1, "nothing was asked twice");
    assert_eq!(rows[0].status, ApprovalStatus::Approved);
    let (_, list) = route(&s, "GET", "/approvals", "");
    let row = &list["approvals"][0];
    assert_eq!(
        (&row["decidedBy"], &row["autoReason"]),
        (&json!("auto"), &json!("judge_allowed"))
    );
    let key = format!("approval_{}", rows[0].id);
    let session = lock_sessions(&s.sessions).get(&id).cloned().unwrap();
    let log = session.storage.lock().unwrap();
    let fact = |k: &str| log.get_register("fact", k).cloned().unwrap();
    let audit = fact(&key);
    assert_eq!(
        (&audit["source"], &audit["judgeModel"]),
        (&json!("auto"), &json!("judge-m"))
    );
    // The reason held a known secret: only its marker is kept.
    assert!(!audit.to_string().contains(CANARY), "{audit}");
    assert_eq!(fact(&format!("{key}_outcome"))["outcome"], "applied");
    let roles = log.usages().iter().filter(|u| u.usage["role"] == "judge");
    assert_eq!(roles.count(), 1);
    println!("flow finished");
}
