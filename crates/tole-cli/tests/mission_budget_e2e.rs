//! #1494: resumable budget semantics, with the REAL binary and a mock provider
//! that never completes the mission: every turn is one provider step of 2
//! tokens. Steps and tokens count the whole session, so a resume whose ceiling
//! is at or under what the session used is refused with the counter, before
//! any turn; the budget line says what is left.

mod common;
use common::TestDir;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Stdio;

/// Answers every request with a final message and 1 + 1 tokens.
fn spawn_mock() -> String {
    spawn_mock_with(json!({"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}))
}

/// The same, with the `usage` object every reply reports.
fn spawn_mock_with(usage: Value) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let usage = usage.clone();
            std::thread::spawn(move || {
                let mut s = stream;
                let mut buf = Vec::new();
                let mut chunk = [0u8; 16384];
                let mut streamed = false;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while std::time::Instant::now() < deadline {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        if let Ok(v) = serde_json::from_slice::<Value>(&buf[h + 4..]) {
                            streamed = v.get("stream").and_then(Value::as_bool) == Some(true);
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let usage = usage.clone();
                let (ctype, body) = if streamed {
                    let mut out = String::new();
                    for part in ["Work continues.", ""] {
                        out.push_str(&format!(
                            "data: {}\n\n",
                            json!({"choices": [{"index": 0,
                                "delta": {"content": part}, "finish_reason": null}]})
                        ));
                    }
                    out.push_str(&format!(
                        "data: {}\n\n",
                        json!({"choices": [], "usage": usage})
                    ));
                    out.push_str("data: [DONE]\n\n");
                    ("text/event-stream", out)
                } else {
                    let reply = json!({
                        "id": "c", "object": "chat.completion", "created": 1, "model": "mock",
                        "choices": [{"index": 0, "message": {"role": "assistant",
                            "content": "Work continues."}, "finish_reason": "stop"}],
                        "usage": usage
                    });
                    ("application/json", reply.to_string())
                };
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\
                         Connection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            });
        }
    });
    format!("http://{addr}/v1")
}

struct Run {
    out: String,
    err: String,
    code: i32,
}

impl Run {
    fn session(&self) -> String {
        self.out
            .lines()
            .find_map(|l| l.strip_prefix("mission: "))
            .expect("session id")
            .to_string()
    }
}

/// `tole mission` against the mock; `sandbox_off` lets a `--verify` gate run
/// unsandboxed so the test does not depend on the host's bubblewrap.
fn mission(base: &str, home: &std::path::Path, sessions: &std::path::Path, args: &[&str]) -> Run {
    let mut cmd = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), home, &[]);
    cmd.arg("mission")
        .args(["-s", sessions.to_str().unwrap(), "--yes"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("TOLE_BASE_URL", base)
        .env("TOLE_MODEL", "mock-model")
        .env("TOLE_API_KEY", "sk-test")
        .env_remove("TOLE_MEMORY")
        .env_remove("TOLE_MEMORY_NAMESPACE")
        .env_remove("TOLE_SYSTEM_PROMPT")
        .env_remove("TOLE_TRUST")
        .env_remove("TOLE_AGENT_DEPTH")
        .env_remove("TOLE_STREAM");
    let o = cmd.output().expect("run tole");
    Run {
        out: String::from_utf8_lossy(&o.stdout).to_string(),
        err: String::from_utf8_lossy(&o.stderr).to_string(),
        code: o.status.code().unwrap_or(-1),
    }
}

/// A user config home whose `verify` consumer runs unsandboxed.
fn home(dir: &TestDir) -> std::path::PathBuf {
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("tole")).unwrap();
    std::fs::write(
        home.join("tole/config.toml"),
        "[sandbox.consumers]\nverify = \"off\"\n",
    )
    .unwrap();
    home
}

fn ledger_lines(sessions: &std::path::Path, id: &str) -> usize {
    std::fs::read_to_string(sessions.join(format!("{id}.jsonl")))
        .unwrap()
        .lines()
        .count()
}

#[test]
fn a_resume_at_or_under_the_used_steps_is_refused_with_the_counter() {
    let base = spawn_mock();
    let dir = TestDir::new("tole-mission-budget-steps");
    let sessions = dir.join("sessions");
    let home = home(&dir);
    let r = mission(&base, &home, &sessions, &["--max-steps", "3", "the goal"]);
    assert!(r.out.contains("status: exhausted_steps"), "{}", r.out);
    let id = r.session();
    let before = ledger_lines(&sessions, &id);

    // The old behaviour: an instant exhaust with zero turns. Now a refusal.
    let r2 = mission(
        &base,
        &home,
        &sessions,
        &["--resume", &id, "--max-steps", "3"],
    );
    assert_ne!(r2.code, 0, "{}", r2.err);
    assert!(
        r2.err.contains("3/3 steps used; pass --max-steps >= 4"),
        "{}",
        r2.err
    );
    assert!(
        !r2.err.contains("turn(s)"),
        "no turn, no exhaustion line: {}",
        r2.err
    );
    assert!(
        !r2.out.contains("status:"),
        "no summary of a run that did not start: {}",
        r2.out
    );
    assert_eq!(
        ledger_lines(&sessions, &id),
        before,
        "the session is untouched"
    );

    // Under the used count is refused the same way.
    let r3 = mission(
        &base,
        &home,
        &sessions,
        &["--resume", &id, "--max-steps", "1"],
    );
    assert!(
        r3.err.contains("3/1 steps used; pass --max-steps >= 4"),
        "{}",
        r3.err
    );

    // The named value works, and the run says what was left when it began.
    let r4 = mission(
        &base,
        &home,
        &sessions,
        &["--resume", &id, "--max-steps", "4"],
    );
    assert!(
        r4.err
            .contains("mission: budget steps 3/4 (1 left); tokens 6/4.0M"),
        "{}",
        r4.err
    );
    assert!(r4.out.contains("turns: 1"), "{}", r4.out);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_resume_at_or_under_the_used_tokens_is_refused_with_the_counter() {
    let base = spawn_mock();
    let dir = TestDir::new("tole-mission-budget-tokens");
    let sessions = dir.join("sessions");
    let home = home(&dir);
    let r = mission(&base, &home, &sessions, &["--max-tokens", "6", "the goal"]);
    assert!(r.out.contains("status: exhausted_tokens"), "{}", r.out);
    let id = r.session();
    let r2 = mission(
        &base,
        &home,
        &sessions,
        &["--resume", &id, "--max-tokens", "6"],
    );
    assert_ne!(r2.code, 0, "{}", r2.err);
    assert!(
        r2.err.contains("6/6 tokens used; pass --max-tokens >= 7"),
        "{}",
        r2.err
    );
    assert!(
        !r2.err.contains("steps used"),
        "only the spent counter: {}",
        r2.err
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_stop_line_carries_what_is_left() {
    let base = spawn_mock();
    let dir = TestDir::new("tole-mission-budget-left");
    let sessions = dir.join("sessions");
    let r = mission(
        &base,
        &home(&dir),
        &sessions,
        &["--max-steps", "2", "the goal"],
    );
    assert!(
        r.err.contains("mission: budget steps 0/2 (2 left)"),
        "{}",
        r.err
    );
    assert!(
        r.err.contains(
            "mission: step budget exhausted (2/2) after 2 turn(s); steps 2/2 (0 left); \
             tokens 4/4.0M (3.9M left); time 0/60 min (60 left, this run)"
        ),
        "{}",
        r.err
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// What `--max-tokens` counts (#1494): the prompt tokens the provider reports,
/// cached ones INCLUDED (cached is a subset of the prompt, never added on top),
/// plus the completion tokens, summed over every provider step of the session.
/// A step of 1000 prompt (990 of them cached) + 10 completion is 1010, so a
/// ceiling of 2500 trips at the third step with 3030 counted, and the report
/// and the verdict give the same number.
#[test]
fn the_token_counter_sums_prompt_cached_included_plus_completion() {
    let usage = json!({"prompt_tokens": 1000, "completion_tokens": 10, "total_tokens": 1010,
                       "prompt_tokens_details": {"cached_tokens": 990}});
    let base = spawn_mock_with(usage);
    let dir = TestDir::new("tole-mission-budget-counter");
    let sessions = dir.join("sessions");
    let home = home(&dir);
    let r = mission(
        &base,
        &home,
        &sessions,
        &["--max-tokens", "2500", "the goal"],
    );
    assert!(r.out.contains("status: exhausted_tokens"), "{}", r.out);
    assert!(
        r.err
            .contains("token budget exhausted (3030/2500) after 3 turn(s)"),
        "{}",
        r.err
    );
    // The warning of the second turn start (2020 of 2500 is past 80%) used the same number.
    assert!(
        r.err.contains("token budget at 80% (2.0k of 2.5k)"),
        "{}",
        r.err
    );
    let st = std::fs::read_to_string(sessions.join(format!("{}.jsonl", r.session()))).unwrap();
    assert!(
        st.contains("\"tokens_in_out\":3030"),
        "the register agrees: {st}"
    );
    // The resume refusal reads the very same counter.
    let r2 = mission(
        &base,
        &home,
        &sessions,
        &["--resume", &r.session(), "--max-tokens", "3000"],
    );
    assert!(
        r2.err
            .contains("3030/3000 tokens used; pass --max-tokens >= 3031"),
        "{}",
        r2.err
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `tole` that needs no provider: `mission status` reads a file.
fn status(sessions: &std::path::Path, id: &str) -> Run {
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_tole"))
        .args(["mission", "status", id, "-s", sessions.to_str().unwrap()])
        .env_remove("TOLE_API_KEY")
        .env_remove("TOLE_BASE_URL")
        .stdin(Stdio::null())
        .output()
        .expect("run tole");
    Run {
        out: String::from_utf8_lossy(&o.stdout).to_string(),
        err: String::from_utf8_lossy(&o.stderr).to_string(),
        code: o.status.code().unwrap_or(-1),
    }
}

#[test]
fn plus_n_extends_what_the_session_already_used() {
    let base = spawn_mock();
    let dir = TestDir::new("tole-mission-budget-plus");
    let sessions = dir.join("sessions");
    let home = home(&dir);
    let r = mission(&base, &home, &sessions, &["--max-steps", "3", "the goal"]);
    let id = r.session();
    // 3 steps used: +2 leaves room for exactly two more.
    let r2 = mission(
        &base,
        &home,
        &sessions,
        &["--resume", &id, "--max-steps", "+2"],
    );
    assert!(
        r2.err.contains("mission: budget steps 3/5 (2 left)"),
        "{}",
        r2.err
    );
    assert!(
        r2.out.contains("turns: 2") && r2.out.contains("status: exhausted_steps"),
        "{}",
        r2.out
    );
    // The next resume is relative to the NEW usage (5), no arithmetic needed.
    let r3 = mission(
        &base,
        &home,
        &sessions,
        &["--resume", &id, "--max-steps", "+1"],
    );
    assert!(
        r3.err.contains("mission: budget steps 5/6 (1 left)"),
        "{}",
        r3.err
    );
    // Tokens too: 6 used by 3 steps of 2; +4 is two more steps.
    let t = mission(
        &base,
        &home,
        &sessions,
        &["--max-tokens", "6", "tokens goal"],
    );
    let t2 = mission(
        &base,
        &home,
        &sessions,
        &["--resume", &t.session(), "--max-tokens", "+4"],
    );
    assert!(t2.err.contains("tokens 6/10 (4 left)"), "{}", t2.err);
    assert!(
        t2.err
            .contains("token budget exhausted (10/10) after 2 turn(s)"),
        "{}",
        t2.err
    );
    // Mixed: an absolute ceiling next to an increment.
    let m = mission(
        &base,
        &home,
        &sessions,
        &[
            "--resume",
            &id,
            "--max-steps",
            "+3",
            "--max-tokens",
            "9000000",
        ],
    );
    assert!(
        m.err.contains("steps 6/9 (3 left); tokens 12/9.0M"),
        "{}",
        m.err
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_malformed_budget_value_is_a_usage_error() {
    let base = spawn_mock();
    let dir = TestDir::new("tole-mission-budget-bad");
    for bad in ["++5", "-5", "5k", "+"] {
        let r = mission(
            &base,
            &home(&dir),
            &dir.join("sessions"),
            &[&format!("--max-steps={bad}"), "g"],
        );
        assert_eq!(r.code, 2, "{bad}: {}", r.err);
        assert!(
            r.err.contains("expected a number or +N"),
            "{bad}: {}",
            r.err
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mission_status_reports_used_left_and_why_it_stopped_without_writing() {
    let base = spawn_mock();
    let dir = TestDir::new("tole-mission-budget-status");
    let sessions = dir.join("sessions");
    let r = mission(
        &base,
        &home(&dir),
        &sessions,
        &["--max-steps", "3", "the goal"],
    );
    let id = r.session();
    let file = sessions.join(format!("{id}.jsonl"));
    let before = std::fs::read(&file).unwrap();
    let st = status(&sessions, &id);
    assert_eq!(st.code, 0, "{}", st.err);
    for want in [
        format!("session: {id}"),
        "status:  exhausted_steps".to_string(),
        "steps:   3/3 used, 0 left; resume with --max-steps >= 4 or +N".to_string(),
        "tokens:  6/4.0M used, 3.9M left".to_string(),
        "minutes: 0/60 in the last run".to_string(),
    ] {
        assert!(st.out.contains(&want), "{want}\n{}", st.out);
    }
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "status wrote to the session"
    );
    let none = status(&sessions, "mission-nope");
    assert_ne!(none.code, 0);
    assert!(none.err.contains("not found"), "{}", none.err);
    let _ = std::fs::remove_dir_all(&dir);
}
