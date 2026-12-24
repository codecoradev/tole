//! `tole mission` against a scripted provider: the mock and the run helpers of
//! the `mission_turn_cap_*` and `mission_progress_e2e` tests.

#![allow(dead_code)]

#[path = "../common/mod.rs"]
pub mod common;
pub use common::TestDir;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// The per-turn cap of `tole-core` and the mission's patience for it.
pub const TURN_CAP: usize = tole_core::turn::MAX_STEPS;
pub const TRIPS: u64 = tole_cli::config_apply::DEFAULT_TURN_CAP_TRIPS;

/// What the mock answers to request number `n` (counted from 0).
pub enum Reply {
    /// A tool call.
    Tool(&'static str, Value),
    /// A final answer with this text.
    Final(&'static str),
}

/// A `todo_write` call whose input differs with `n`, so the repeated-call loop
/// guard never fires.
pub fn todo(n: usize) -> Reply {
    let todo = json!({"content": format!("step {n}"), "status": "in_progress"});
    Reply::Tool("todo_write", json!({"todos": [todo]}))
}

pub const DONE: Reply = Reply::Final("All done.\nMISSION_COMPLETE");

/// A mock that answers every request with a `todo_write` call (a `job_poll`
/// call when `poll`: a model waiting on a job) whose input differs each time,
/// so the repeated-call loop guard never fires, until `finish_at` requests
/// were served; from then on it declares the mission complete.
/// `usize::MAX` never finishes.
pub fn spawn_mock(finish_at: usize, poll: bool) -> String {
    spawn_script(1, move |n| match n {
        n if n >= finish_at => DONE,
        n if poll => Reply::Tool("job_poll", json!({"job": format!("job-{n}")})),
        n => todo(n),
    })
}

/// A mock that serves `script(n)` to request `n` of the whole run (the count
/// survives a resume only within one mock) and reports `tokens` prompt tokens
/// for every request.
pub fn spawn_script(
    tokens: u64,
    script: impl Fn(usize) -> Reply + Send + Sync + 'static,
) -> String {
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
pub struct Ran {
    pub out: String,
    pub err: String,
    pub code: i32,
}

impl Ran {
    pub fn line(&self, key: &str) -> &str {
        self.out
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .unwrap_or_else(|| panic!("no `{key}` line: {}", self.out))
    }
    pub fn count(&self, key: &str) -> u64 {
        let line = self.out.lines().find(|l| l.starts_with("turns:")).unwrap();
        let at = line
            .find(key)
            .unwrap_or_else(|| panic!("no {key} in {line}"));
        let tail = line[at + key.len()..].trim_start();
        let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap()
    }
    pub fn session(&self) -> &str {
        self.line("mission: ")
    }
    pub fn status(&self) -> &str {
        self.line("status: ")
    }
}

/// `tole mission` against `base` in `dir`, with `flags`; `resume` continues
/// that session of the same `dir` instead of starting a new one.
pub fn run_in(dir: &TestDir, base: &str, flags: &[&str], resume: Option<&str>) -> Ran {
    run_in_cfg(dir, base, flags, resume, None)
}

/// The same, with an owner-set `mission.turn_cap_trips` in the home's user
/// config (`None` = no config file, the default patience).
pub fn run_in_cfg(
    dir: &TestDir,
    base: &str,
    flags: &[&str],
    resume: Option<&str>,
    turn_cap_trips: Option<u64>,
) -> Ran {
    if let Some(n) = turn_cap_trips {
        let cfg = dir.join("home").join("tole");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(
            cfg.join("config.toml"),
            format!("[mission]\nturn_cap_trips = {n}\n"),
        )
        .unwrap();
    }
    let mut args = flags.to_vec();
    if let Some(id) = resume {
        args.extend(["--resume", id]);
    }
    args.push("write the change");
    run_args(dir, base, &args)
}

/// `tole mission -s <dir>/sessions --yes <args>`, run in `<dir>/work`.
pub fn run_args(dir: &TestDir, base: &str, args: &[&str]) -> Ran {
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
    cmd.args(["mission", "-s", sessions.to_str().unwrap(), "--yes"])
        .args(args)
        .current_dir(&work)
        .stdin(Stdio::null());
    let o = cmd.output().expect("run tole");
    Ran {
        out: String::from_utf8_lossy(&o.stdout).into(),
        err: String::from_utf8_lossy(&o.stderr).into(),
        code: o.status.code().unwrap_or(-1),
    }
}
