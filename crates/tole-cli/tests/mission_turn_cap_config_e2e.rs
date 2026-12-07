//! #1239 `mission.turn_cap_trips` (the owner's patience for capped turns):
//! the configured values, split out of `mission_turn_cap_e2e.rs` to keep that
//! file under the size cap. The loop behavior lives there; this file covers a
//! patience of 1, the unset default, and the refused values (0, above
//! `u32::MAX`).

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

mod common;
use common::TestDir;

/// The per-turn cap of `tole-core` and the mission's patience for it.
const TURN_CAP: usize = tole_core::turn::MAX_STEPS;
const TRIPS: u64 = tole_cli::config_apply::DEFAULT_TURN_CAP_TRIPS;

/// What the mock answers to request number `n` (counted from 0).
enum Reply {
    /// A tool call.
    Tool(&'static str, Value),
    /// A final answer with this text.
    Final(&'static str),
}

/// A `todo_write` call whose input differs with `n`, so the repeated-call loop
/// guard never fires.
fn todo(n: usize) -> Reply {
    let todo = json!({"content": format!("step {n}"), "status": "in_progress"});
    Reply::Tool("todo_write", json!({"todos": [todo]}))
}

const DONE: Reply = Reply::Final("All done.\nMISSION_COMPLETE");

/// A mock that answers every request with a `todo_write` call (a `job_poll`
/// call when `poll`: a model waiting on a job) whose input differs each time,
/// so the repeated-call loop guard never fires, until `finish_at` requests
/// were served; from then on it declares the mission complete.
/// `usize::MAX` never finishes.
fn spawn_mock(finish_at: usize, poll: bool) -> String {
    spawn_script(1, move |n| match n {
        n if n >= finish_at => DONE,
        n if poll => Reply::Tool("job_poll", json!({"job": format!("job-{n}")})),
        n => todo(n),
    })
}

/// A mock that serves `script(n)` to request `n` of the whole run (the count
/// survives a resume only within one mock) and reports `tokens` prompt tokens
/// for every request.
fn spawn_script(tokens: u64, script: impl Fn(usize) -> Reply + Send + Sync + 'static) -> String {
    let script = Arc::new(script);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let served = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let served = Arc::clone(&served);
            let script = Arc::clone(&script);
            std::thread::spawn(move || {
                let mut s = stream;
                let (mut buf, mut chunk) = (Vec::new(), [0u8; 16384]);
                let mut streamed = false;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while std::time::Instant::now() < deadline {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        if let Ok(v) = serde_json::from_slice::<Value>(&buf[h + 4..]) {
                            streamed = v["stream"].as_bool() == Some(true);
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let n = served.fetch_add(1, Ordering::SeqCst);
                let usage = json!({"prompt_tokens": tokens, "completion_tokens": 0,
                                   "total_tokens": tokens});
                let (content, calls) = match script(n) {
                    Reply::Final(text) => (json!(text), json!([])),
                    Reply::Tool(name, args) => {
                        let call = json!({"index": 0, "id": format!("call_{n}"), "type": "function",
                            "function": {"name": name, "arguments": args.to_string()}});
                        (Value::Null, json!([call]))
                    }
                };
                let (ctype, body) = if streamed {
                    let mut delta = json!({"content": content});
                    if !calls.as_array().unwrap().is_empty() {
                        delta = json!({"tool_calls": calls});
                    }
                    let chunk = json!({"choices": [{"index": 0, "delta": delta,
                                                    "finish_reason": null}]});
                    let tail = json!({"choices": [], "usage": usage});
                    let sse = format!("data: {chunk}\n\ndata: {tail}\n\ndata: [DONE]\n\n");
                    ("text/event-stream", sse)
                } else {
                    let reply = json!({"id": "c", "object": "chat.completion", "created": 1,
                        "model": "mock", "usage": usage,
                        "choices": [{"index": 0, "finish_reason": "stop", "message":
                            {"role": "assistant", "content": content, "tool_calls": calls}}]});
                    ("application/json", reply.to_string())
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    format!("http://{addr}/v1")
}

/// What `tole mission` printed and how it exited.
struct Ran {
    out: String,
    err: String,
    code: i32,
}

impl Ran {
    fn line(&self, key: &str) -> &str {
        self.out
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .unwrap_or_else(|| panic!("no `{key}` line: {}", self.out))
    }
    fn count(&self, key: &str) -> u64 {
        let line = self.out.lines().find(|l| l.starts_with("turns:")).unwrap();
        let at = line
            .find(key)
            .unwrap_or_else(|| panic!("no {key} in {line}"));
        let tail = line[at + key.len()..].trim_start();
        let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap()
    }
    fn status(&self) -> &str {
        self.line("status: ")
    }
}

/// The same, with an owner-set `mission.turn_cap_trips` in the home's user
/// config (`None` = no config file, the default patience).
fn run_in_cfg(
    dir: &TestDir,
    base: &str,
    flags: &[&str],
    resume: Option<&str>,
    turn_cap_trips: Option<u64>,
) -> Ran {
    let sessions = dir.join("sessions");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let env: Vec<(&str, String)> = [
        ("TOLE_BASE_URL", base.to_string()),
        ("TOLE_MODEL", "mock-model".to_string()),
        ("TOLE_API_KEY", "sk-test".to_string()),
    ]
    .to_vec();
    let env_ref: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut cmd = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &dir.join("home"), &env_ref);
    if let Some(n) = turn_cap_trips {
        let cfg = dir.join("home").join("tole");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(
            cfg.join("config.toml"),
            format!("[mission]\nturn_cap_trips = {n}\n"),
        )
        .unwrap();
    }
    cmd.args(["mission", "-s", sessions.to_str().unwrap(), "--yes"])
        .args(flags);
    if let Some(id) = resume {
        cmd.args(["--resume", id]);
    }
    cmd.arg("write the change")
        .current_dir(&work)
        .stdin(Stdio::null());
    let o = cmd.output().expect("run tole");
    Ran {
        out: String::from_utf8_lossy(&o.stdout).into(),
        err: String::from_utf8_lossy(&o.stderr).into(),
        code: o.status.code().unwrap_or(-1),
    }
}

/// AC2 with `mission.turn_cap_trips = 1`: the FIRST capped turn ends the
/// mission as `exhausted_turn_cap` — the owner's patience is one turn.
#[test]
fn a_turn_cap_trips_of_one_stops_after_the_first_capped_turn() {
    let dir = TestDir::new("tole-mission-cap-trips1");
    let r = run_in_cfg(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "200"],
        None,
        Some(1),
    );
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 1, "{}", r.out);
    assert_eq!(r.count("steps:"), TURN_CAP as u64, "{}", r.out);
    assert!(r.err.contains("32-step cap (1/1)"), "{}", r.err);
}

/// AC2 default: without the key the patience is exactly what it always was
/// (`DEFAULT_TURN_CAP_TRIPS` capped turns, `(3/3)` on stderr).
#[test]
fn the_unset_key_keeps_the_default_patience_of_three() {
    let dir = TestDir::new("tole-mission-cap-trips-default");
    let r = run_in_cfg(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "500"],
        None,
        None,
    );
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
    assert!(r.err.contains("32-step cap (3/3)"), "{}", r.err);
}

/// `turn_cap_trips = 0` is refused: a mission that tolerates nothing would
/// stop before its first turn.
#[test]
fn a_turn_cap_trips_of_zero_is_refused() {
    let dir = TestDir::new("tole-mission-cap-trips0");
    let mut cmd = common::hermetic_command(
        env!("CARGO_BIN_EXE_tole"),
        &dir.join("home"),
        &[
            ("TOLE_BASE_URL", "http://127.0.0.1:1/v1"),
            ("TOLE_MODEL", "mock-model"),
            ("TOLE_API_KEY", "sk-test"),
        ],
    );
    let cfg = dir.join("home").join("tole");
    std::fs::create_dir_all(&cfg).unwrap();
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(cfg.join("config.toml"), "[mission]\nturn_cap_trips = 0\n").unwrap();
    cmd.args([
        "mission",
        "-s",
        dir.join("sessions").to_str().unwrap(),
        "--yes",
    ])
    .arg("write the change")
    .current_dir(&work)
    .stdin(Stdio::null());
    let o = cmd.output().expect("run tole");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{}", err);
    assert!(err.contains("mission.turn_cap_trips"), "{}", err);
}

/// A value above u32::MAX is refused at validation (the loop stores the trip
/// count as u32; 2^32 would truncate to 0 after validation otherwise).
#[test]
fn a_turn_cap_trips_above_u32_is_refused() {
    let dir = TestDir::new("tole-mission-cap-trips-u32");
    let mut cmd = common::hermetic_command(
        env!("CARGO_BIN_EXE_tole"),
        &dir.join("home"),
        &[
            ("TOLE_BASE_URL", "http://127.0.0.1:1/v1"),
            ("TOLE_MODEL", "mock-model"),
            ("TOLE_API_KEY", "sk-test"),
        ],
    );
    let cfg = dir.join("home").join("tole");
    std::fs::create_dir_all(&cfg).unwrap();
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(
        cfg.join("config.toml"),
        format!("[mission]\nturn_cap_trips = {}\n", u64::from(u32::MAX) + 1),
    )
    .unwrap();
    cmd.args([
        "mission",
        "-s",
        dir.join("sessions").to_str().unwrap(),
        "--yes",
    ])
    .arg("write the change")
    .current_dir(&work)
    .stdin(Stdio::null());
    let o = cmd.output().expect("run tole");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{}", err);
    assert!(err.contains("at most"), "{}", err);
}
