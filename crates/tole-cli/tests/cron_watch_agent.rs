//! A watch-fired agent run (#1392) against a recording mock provider: the
//! model is never called for a baseline or a tick with no change, and the one
//! run a change fires is told what changed as metadata only, read-only.
#![cfg(all(unix, feature = "shell-tools"))]

mod common;
use common::TestDir;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};
use tole_cli::cron::watch::Spec;
use tole_cli::cron::{self, CreateSpec, TickOptions};
use tole_core::ledger::RunStatus;

const T: i64 = 1_767_225_600;
const OPTS: TickOptions = TickOptions::standalone(1);

/// The request bodies the mock saw, in order.
fn seen() -> &'static Mutex<Vec<Value>> {
    static S: OnceLock<Mutex<Vec<Value>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

fn answer(stream: bool) -> String {
    let usage = json!({"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2});
    let (ctype, body) = if stream {
        let delta = json!({"choices": [{"index": 0, "delta": {"content": "reviewed"},
            "finish_reason": null}]});
        let end = json!({"choices": [], "usage": usage});
        (
            "text/event-stream",
            format!("data: {delta}\n\ndata: {end}\n\ndata: [DONE]\n\n"),
        )
    } else {
        let msg = json!({"id": "c", "object": "chat.completion", "created": 1, "model": "mock",
            "choices": [{"index": 0, "finish_reason": "stop",
                "message": {"role": "assistant", "content": "reviewed"}}], "usage": usage});
        ("application/json", msg.to_string())
    };
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn provider() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let (mut buf, mut chunk) = (Vec::new(), [0u8; 16384]);
                let mut body = Value::Null;
                loop {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        if let Ok(v) = serde_json::from_slice::<Value>(&buf[h + 4..]) {
                            body = v;
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let stream = body["stream"].as_bool() == Some(true);
                seen().lock().unwrap().push(body);
                let _ = s.write_all(answer(stream).as_bytes());
            }
        });
        std::env::set_var("TOLE_BASE_URL", format!("http://{addr}/v1"));
        std::env::set_var("TOLE_MODEL", "mock-model");
        std::env::set_var("TOLE_API_KEY", "sk-test-cron-watch-agent");
    });
}

#[test]
fn only_a_change_calls_the_model_and_it_is_told_metadata_read_only() {
    provider();
    let (cron, work) = (
        TestDir::new("tole-watchagent-cron"),
        TestDir::new("tole-watchagent-work"),
    );
    std::fs::create_dir_all(work.join("inbox")).unwrap();
    std::fs::write(work.join("inbox/a.txt"), "AGENT-FILE-BODY").unwrap();
    let spec = CreateSpec {
        id: Some("w".into()),
        schedule: "@every 5m".into(),
        prompt: Some("WATCHAGENT review the new files".into()),
        workdir: work.to_path_buf(),
        watch: Some(Spec::parse("folder:inbox").unwrap()),
        ..CreateSpec::default()
    };
    cron::create(&cron, spec, T).unwrap();
    let mine = || -> Vec<Value> {
        seen()
            .lock()
            .unwrap()
            .iter()
            .filter(|b| b.to_string().contains("WATCHAGENT"))
            .cloned()
            .collect()
    };
    let tick = |n: i64| cron::tick(&cron, T + n * 300, &OPTS).unwrap();

    assert_eq!(tick(1).ran.len(), 1, "the baseline settles");
    assert_eq!(tick(2).ran.len(), 1, "no change settles");
    assert!(mine().is_empty(), "no model call without a change");

    std::fs::write(work.join("inbox/b.txt"), "AGENT-FILE-BODY-2").unwrap();
    let r = tick(3);
    assert_eq!(r.ran[0].1, RunStatus::Ok);
    let calls = mine();
    assert_eq!(calls.len(), 1, "one model call for the change");
    let text = calls[0]["messages"].to_string();
    assert!(text.contains("UNTRUSTED WEBHOOK DATA"), "{text}");
    assert!(text.contains("added 1: b.txt"), "{text}");
    assert!(!text.contains("AGENT-FILE-BODY"), "metadata only");
    let tools = calls[0]["tools"].to_string();
    assert!(!tools.contains("write_file"), "read-only: {tools}");

    assert_eq!(tick(4).ran.len(), 1);
    assert_eq!(mine().len(), 1, "the same state again calls nothing");

    // Control: `cron run` is unconditional, gets no change context and, unlike
    // the watch run, has the Write tools.
    cron::run_now(&cron, "w", T + 5 * 300, &OPTS).unwrap();
    let calls = mine();
    assert_eq!(calls.len(), 2);
    assert!(calls[1]["tools"].to_string().contains("write_file"));
    assert!(!calls[1]["messages"].to_string().contains("UNTRUSTED"));
}

#[test]
fn names_are_shown_without_format_characters_and_the_run_does_not_see_itself() {
    provider();
    let (cron, work) = (
        TestDir::new("tole-watchagent2-cron"),
        TestDir::new("tole-watchagent2-work"),
    );
    std::fs::write(work.join("a.txt"), "a").unwrap();
    let spec = CreateSpec {
        id: Some("w".into()),
        schedule: "@every 5m".into(),
        prompt: Some("ZWAGENT review the new files".into()),
        workdir: work.to_path_buf(),
        // The workdir itself: the run's own session lands in `.tole` below it.
        watch: Some(Spec::parse("folder:.").unwrap()),
        ..CreateSpec::default()
    };
    cron::create(&cron, spec, T).unwrap();
    let mine = || -> Vec<Value> {
        let all = seen().lock().unwrap();
        all.iter()
            .filter(|b| b.to_string().contains("ZWAGENT"))
            .cloned()
            .collect()
    };
    let tick = |n: i64| cron::tick(&cron, T + n * 300, &OPTS).unwrap();
    tick(1);
    // Bidi override, zero-width space, a newline and a tab in a name.
    std::fs::write(work.join("x\u{202E}y\u{200B}z\nq\tr.txt"), "b").unwrap();
    assert_eq!(tick(2).ran[0].1, RunStatus::Ok);
    let calls = mine();
    assert_eq!(calls.len(), 1);
    let text = calls[0]["messages"].to_string();
    assert!(text.contains("xyzqr.txt"), "{text}");
    assert!(
        !text.contains('\u{202E}') && !text.contains('\u{200B}'),
        "{text}"
    );
    assert!(work.join(".tole").exists(), "the run wrote its session");
    // The session it wrote is not a change.
    assert_eq!(tick(3).ran.len(), 1);
    assert_eq!(mine().len(), 1, "the run must not trigger itself");
}
