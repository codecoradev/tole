//! #1335, #1336: the warnings of `tole mission` on stderr, with the REAL
//! binary and a mock provider that never declares the mission complete, so
//! every turn is one provider step of 2 tokens and the budgets decide the end.
//! Each warning is printed once per start, not on every turn, and changes no
//! status or exit code.

mod common;
use common::TestDir;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};

const NO_GATE: &str = "mission: no --verify gate; MISSION_COMPLETE alone will settle";
const ALWAYS_OK: &str = "looks like it always succeeds";

/// Answers every request with a final message and 1 + 1 tokens.
fn spawn_mock() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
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
                let usage = json!({"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2});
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
    fn count(&self, needle: &str) -> usize {
        self.err.matches(needle).count()
    }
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
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tole"));
    cmd.arg("mission")
        .args(["-s", sessions.to_str().unwrap(), "--yes"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PATH", common::path_without_sibling_binaries())
        .env("CODECORA_HOME", home)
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

#[test]
fn no_gate_and_a_nearing_step_budget_are_each_said_once_not_every_turn() {
    let base = spawn_mock();
    let dir = TestDir::new("tole-mission-warn-steps");
    let sessions = dir.join("sessions");
    let r = mission(
        &base,
        &home(&dir),
        &sessions,
        &["--max-steps", "10", "the goal"],
    );
    // A warning, not a change: the mission still runs 10 turns and settles as before.
    assert_ne!(r.code, 0, "{}", r.err);
    assert!(r.out.contains("status: exhausted_steps"), "{}", r.out);
    assert!(r.out.contains("turns: 10"), "{}", r.out);
    assert_eq!(r.count(NO_GATE), 1, "{}", r.err);
    assert_eq!(r.count(ALWAYS_OK), 0, "{}", r.err);
    // 8 of 10 steps is the first turn start past 80%; turns 9 and 10 are silent.
    assert_eq!(r.count("budget at"), 1, "{}", r.err);
    assert!(
        r.err
            .contains("mission: step budget at 80% (8 of 10); tokens 16 of 4.0M"),
        "{}",
        r.err
    );
    // The warning comes before the turn it precedes, after the start line.
    let at = |s: &str| r.err.find(s).unwrap_or_else(|| panic!("{s}: {}", r.err));
    assert!(at("mission: session ") < at(NO_GATE) && at(NO_GATE) < at("budget at"));
    assert!(at("budget at") < at("step budget exhausted"));

    // A resume is a start of its own: the gate line again, and the budget that
    // is already past 80% once, before the first turn, not on each later turn.
    let r2 = mission(
        &base,
        &home(&dir),
        &sessions,
        &["--resume", &r.session(), "--max-steps", "12", "the goal"],
    );
    assert!(r2.out.contains("status: exhausted_steps"), "{}", r2.out);
    assert_eq!(r2.count(NO_GATE), 1, "{}", r2.err);
    assert_eq!(
        r2.count("mission: step budget at 83% (10 of 12)"),
        1,
        "{}",
        r2.err
    );
    assert_eq!(r2.count("budget at"), 1, "{}", r2.err);
    assert!(r2.err.find(NO_GATE) < r2.err.find("budget at"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_nearing_token_budget_is_said_once_and_settles_as_before() {
    let base = spawn_mock();
    let dir = TestDir::new("tole-mission-warn-tokens");
    let sessions = dir.join("sessions");
    let r = mission(
        &base,
        &home(&dir),
        &sessions,
        &["--max-tokens", "10", "--verify", "test -d .", "the goal"],
    );
    assert!(r.out.contains("status: exhausted_tokens"), "{}", r.out);
    assert_eq!(
        r.count("mission: token budget at 80% (8 of 10); steps 4/"),
        1,
        "{}",
        r.err
    );
    assert_eq!(r.count("budget at"), 1, "{}", r.err);
    // A real gate: neither gate line.
    assert_eq!(r.count(NO_GATE), 0, "{}", r.err);
    assert_eq!(r.count(ALWAYS_OK), 0, "{}", r.err);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_trivial_gate_is_named_once_per_start_and_still_runs() {
    let base = spawn_mock();
    let dir = TestDir::new("tole-mission-warn-gate");
    let sessions = dir.join("sessions");
    // The gate leaves a line per run in a file, so the test sees it ran; the
    // secret-like word must never reach the warning.
    let ran = dir.join("gate-ran");
    let gate = format!(
        "  GATE_TOKEN=abc123 echo ran >> {} || true  ",
        ran.display()
    );
    let r = mission(
        &base,
        &home(&dir),
        &sessions,
        &["--max-steps", "3", "--verify", &gate, "the goal"],
    );
    assert_ne!(r.code, 0, "{}", r.err);
    assert!(r.out.contains("status: exhausted_steps"), "{}", r.out);
    assert_eq!(r.count(ALWAYS_OK), 1, "{}", r.err);
    assert!(r.err.contains("(it ends with `|| true`)"), "{}", r.err);
    assert_eq!(r.count(NO_GATE), 0, "{}", r.err);
    // The command is never echoed.
    assert!(
        !r.err.contains("GATE_TOKEN") && !r.err.contains("abc123"),
        "{}",
        r.err
    );
    assert!(!r.err.contains(ran.to_str().unwrap()), "{}", r.err);
    // The warning changed nothing: the gate ran after each of the 3 turns.
    let runs = std::fs::read_to_string(&ran).unwrap_or_default();
    assert_eq!(runs.lines().count(), 3, "gate runs: {runs:?}\n{}", r.err);
    let _ = std::fs::remove_dir_all(&dir);
}
