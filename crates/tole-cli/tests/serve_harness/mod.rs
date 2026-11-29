//! Shared harness for the `tole serve` end-to-end tests (#524): a real
//! serve process over a temp workspace, a scripted provider mock, and a
//! small SSE client.

#![allow(dead_code)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use crate::common;

pub mod discussion_mock;
pub mod raw;
pub mod routes;

/// A new workspace directory for one `Serve`. The six tests of a binary run as
/// threads of ONE process and each starts a serve at once, so a name built from
/// the pid and the clock alone can repeat (a coarse clock, as on a virtualised CI
/// host, gives equal readings), and then one test's `Drop` removes the directory
/// another test is still using (#915: `No such file or directory` from
/// `GET /sessions/{id}/entries` and `workspace root` on resume). The counter
/// makes a repeat impossible within a process.
pub fn workspace_dir() -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    workspace_dir_at(nanos)
}

/// [`workspace_dir`] for a given clock reading (the test pins it).
pub fn workspace_dir_at(nanos: u128) -> std::path::PathBuf {
    unique_dir_at("tole-entries", nanos)
}

/// A directory name under the temp dir that no other call in this process can
/// repeat, whatever the clock says: `prefix`, the process id, a per-process
/// counter and the clock reading. Every test binary that makes its own
/// workspace goes through this one counter (#915, and the same collision in
/// `serve_images`, where two tests of one binary drew the same name and one
/// test's `Drop` removed the directory the other was using).
pub fn unique_dir(prefix: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    unique_dir_at(prefix, nanos)
}

/// [`unique_dir`] for a given clock reading (a test pins it).
pub fn unique_dir_at(prefix: &str, nanos: u128) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("{prefix}-{}-{n}-{nanos:x}", std::process::id()))
}

/// The HOME and CODECORA_HOME of the serve process over `dir`: a sibling of
/// the workspace, so the workspace listing is unchanged and a restart over the
/// same `dir` finds the same home. A test's own `CODECORA_HOME` in `env` wins.
pub fn home_of(dir: &std::path::Path) -> std::path::PathBuf {
    let mut name = dir.file_name().unwrap().to_os_string();
    name.push("-home");
    dir.with_file_name(name)
}

pub struct Serve {
    pub child: Child,
    pub port: u16,
    pub dir: std::path::PathBuf,
    /// Remove `dir` on drop (only the process that created it).
    pub own_dir: bool,
}

impl Serve {
    pub fn spawn(base: &str) -> Self {
        let dir = workspace_dir();
        std::fs::create_dir_all(&dir).unwrap();
        Self::spawn_in(base, dir, true)
    }

    /// A serve process over an existing workspace (a restart, or a second
    /// process contending for the same session files).
    pub fn spawn_in(base: &str, dir: std::path::PathBuf, own_dir: bool) -> Self {
        Self::spawn_in_env(base, dir, own_dir, &[])
    }

    /// A fresh workspace with extra environment for the serve process.
    pub fn spawn_with_env(base: &str, env: &[(&str, &str)]) -> Self {
        let dir = workspace_dir();
        std::fs::create_dir_all(&dir).unwrap();
        Self::spawn_in_env(base, dir, true, env)
    }

    /// A fresh workspace with extra command-line arguments for `tole serve`.
    pub fn spawn_with_args(base: &str, args: &[&str]) -> Self {
        let dir = workspace_dir();
        std::fs::create_dir_all(&dir).unwrap();
        Self::spawn_in_env_args(base, dir, true, &[], args)
    }

    pub fn spawn_in_env(
        base: &str,
        dir: std::path::PathBuf,
        own_dir: bool,
        env: &[(&str, &str)],
    ) -> Self {
        Self::spawn_in_env_args(base, dir, own_dir, env, &[])
    }

    pub fn spawn_in_env_args(
        base: &str,
        dir: std::path::PathBuf,
        own_dir: bool,
        env: &[(&str, &str)],
        args: &[&str],
    ) -> Self {
        let (child, port) = common::spawn_listening(|port| {
            let mut cmd = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &home_of(&dir), &[]);
            cmd.args(["serve", "--port", &port.to_string(), "--token", "t0ken"])
                .args(["--workspace", dir.to_str().unwrap()])
                .args(args)
                .current_dir(&dir)
                .env("TOLE_BASE_URL", base)
                .env("TOLE_MODEL", "mock-model")
                .env("TOLE_API_KEY", "sk-test")
                .envs(env.iter().copied())
                .stdin(Stdio::null())
                .stdout(Stdio::null());
            cmd
        });
        Self {
            child,
            port,
            dir,
            own_dir,
        }
    }

    /// Stop the process (its writer locks are released by the OS).
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn http_with(
        &self,
        method: &str,
        path: &str,
        auth: bool,
        body: Option<&str>,
    ) -> (u16, Value) {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let auth = if auth {
            "Authorization: Bearer t0ken\r\n"
        } else {
            ""
        };
        let req = match body {
            Some(b) => format!(
                "{method} {path} HTTP/1.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
                b.len()
            ),
            None => format!("{method} {path} HTTP/1.1\r\n{auth}Connection: close\r\n\r\n"),
        };
        s.write_all(req.as_bytes()).unwrap();
        let mut reader = BufReader::new(s);
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        let code = status
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        let mut payload = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 {
                break;
            }
            if line == "\r\n" || line == "\n" {
                reader.read_to_string(&mut payload).unwrap();
                break;
            }
        }
        (
            code,
            serde_json::from_str(payload.trim()).unwrap_or(Value::Null),
        )
    }

    pub fn http(&self, method: &str, path: &str, body: Option<&str>) -> (u16, Value) {
        self.http_with(method, path, true, body)
    }

    pub fn session_file(&self, id: &str) -> std::path::PathBuf {
        self.dir.join(".tole/sessions").join(format!("{id}.jsonl"))
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        // A serve that delegated has children outside its own process: its drain
        // ends them (#994), which a SIGKILL would not.
        if home_of(&self.dir).join("tole/delegation").exists() {
            raw::drain(self);
        }
        self.kill();
        if self.own_dir {
            let _ = std::fs::remove_dir_all(&self.dir);
            let _ = std::fs::remove_dir_all(home_of(&self.dir));
        }
    }
}

/// The secret a "PROVIDER_LEAK" failure echoes; the serve under test has it in its environment.
pub const LEAKED: &str = "sk-leak-0123456789abcdefXYZ";

/// Provider mock: answers every call with a short final text; a request
/// mentioning "slow" is answered after `slow_ms`; a conversation with
/// "TOOL_MISSION" asks for a `write_file` (needs approval). #571 outcome
/// triggers: "UNKNOWN_TOOL" asks for an unregistered tool, "LOOP_TOOL"
/// repeats one identical read-only call, "PROVIDER_FAIL" answers HTTP 400.
pub fn spawn_mock(slow_ms: u64) -> String {
    spawn_mock_gated(slow_ms, Vec::new())
}

/// [`spawn_mock`] with gates (#812): a request whose body contains a gate's
/// marker is held at that gate until the test opens it, not for a fixed time,
/// so the test acts while the turn is certainly still at the provider, however
/// loaded the machine is. A request that matches no marker behaves as in
/// [`spawn_mock`].
pub fn spawn_mock_gated(
    slow_ms: u64,
    gates: Vec<(&'static str, std::sync::Arc<common::Gate>)>,
) -> String {
    let gates = std::sync::Arc::new(gates);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let gates = std::sync::Arc::clone(&gates);
            std::thread::spawn(move || {
                let mut s = stream;
                let mut buf = Vec::new();
                let mut chunk = [0u8; 16384];
                let mut body = Value::Null;
                let deadline = Instant::now() + Duration::from_secs(10);
                while Instant::now() < deadline {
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
                let streamed = body.get("stream").and_then(Value::as_bool) == Some(true);
                let seen = body.to_string();
                if let Some((_, gate)) = gates.iter().find(|(marker, _)| seen.contains(marker)) {
                    gate.hold();
                } else if seen.contains("slow") {
                    std::thread::sleep(Duration::from_millis(slow_ms));
                }
                let text = "ENTRIES-ANSWER";
                let msgs = body["messages"].as_array().cloned().unwrap_or_default();
                let last_user = msgs.iter().rposition(|m| m["role"] == "user");
                let has_tool_result = last_user
                    .map(|i| msgs[i + 1..].iter().any(|m| m["role"] == "tool"))
                    .unwrap_or(false);
                // The conversation mentions TOOL_MISSION and no tool result
                // follows the last user message (after a denial the last user
                // message is the denial note, so the call is repeated for the
                // approved replay, then answered once a result is in).
                let all = body.to_string();
                let (tool_name, tool_args, wants_tool) = if all.contains("UNKNOWN_TOOL") {
                    ("no_such_tool", "{}", true)
                } else if all.contains("LOOP_TOOL") {
                    ("read_file", "{\"path\":\"loop.txt\"}", true)
                } else {
                    (
                        "write_file",
                        "{\"path\":\"approved.txt\",\"content\":\"remote ok\"}",
                        !has_tool_result && all.contains("TOOL_MISSION"),
                    )
                };
                if all.contains("PROVIDER_FAIL") {
                    // "PROVIDER_LEAK": the failure text echoes a secret of the serve environment.
                    let leak = if all.contains("PROVIDER_LEAK") {
                        format!(" {LEAKED}")
                    } else {
                        String::new()
                    };
                    let data = format!("{{\"error\":{{\"message\":\"scripted failure{leak}\"}}}}");
                    let _ = s.write_all(
                        format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                            data.len()
                        )
                        .as_bytes(),
                    );
                    return;
                }
                let resp = if streamed {
                    let mut out = String::new();
                    if wants_tool {
                        out.push_str(&format!(
                            "data: {}\n\n",
                            json!({"choices": [{"index": 0, "delta": {"tool_calls": [
                                {"index": 0, "id": "call_1", "function": {
                                    "name": tool_name, "arguments": tool_args}}]},
                                "finish_reason": null}]})
                        ));
                    } else {
                        out.push_str(&format!(
                            "data: {}\n\n",
                            json!({"choices": [{"index": 0, "delta": {"content": text},
                                "finish_reason": null}]})
                        ));
                    }
                    out.push_str(&format!(
                        "data: {}\n\ndata: [DONE]\n\n",
                        json!({"choices": [], "usage": {"prompt_tokens": 1,
                            "completion_tokens": 1, "total_tokens": 2}})
                    ));
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}",
                        out.len()
                    )
                } else {
                    let message = if wants_tool {
                        json!({"role": "assistant", "content": null,
                            "tool_calls": [{"id": "call_1", "type": "function",
                                "function": {"name": tool_name, "arguments": tool_args}}]})
                    } else {
                        json!({"role": "assistant", "content": text})
                    };
                    let data = json!({
                        "id": "c", "object": "chat.completion", "created": 1, "model": "mock",
                        "choices": [{"index": 0, "message": message,
                            "finish_reason": if wants_tool { "tool_calls" } else { "stop" }}],
                        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                    })
                    .to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                        data.len()
                    )
                };
                let _ = s.write_all(resp.as_bytes());
            });
        }
    });
    format!("http://{addr}/v1")
}

pub fn new_session(serve: &Serve) -> String {
    let (code, body) = serve.http("POST", "/sessions", Some("{}"));
    assert_eq!(code, 200, "{body}");
    body["sessionId"].as_str().unwrap().to_string()
}

pub fn prompt(serve: &Serve, id: &str, text: &str) {
    let (code, body) = serve.http(
        "POST",
        &format!("/sessions/{id}/prompt"),
        Some(&json!({"text": text}).to_string()),
    );
    assert_eq!(code, 200, "{body}");
}

/// One parsed SSE frame.
#[derive(Debug, Clone)]
pub struct Frame {
    pub id: Option<u64>,
    pub event: String,
    pub data: Value,
}

/// A live `GET .../events` connection read by a background thread, so tests
/// can wait for frames with a timeout.
pub struct Sse {
    rx: std::sync::mpsc::Receiver<Frame>,
    sock: std::net::TcpStream,
}

impl Sse {
    /// Open a stream. A non-200 answer is returned as `Err((status, body))`.
    pub fn open(serve: &Serve, path: &str, headers: &str, auth: bool) -> Result<Sse, (u16, Value)> {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", serve.port)).unwrap();
        let auth = if auth {
            "Authorization: Bearer t0ken\r\n"
        } else {
            ""
        };
        write!(
            s,
            "GET {path} HTTP/1.1\r\n{auth}{headers}Connection: close\r\n\r\n"
        )
        .unwrap();
        let mut reader = BufReader::new(s.try_clone().unwrap());
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        let code: u16 = status
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
        }
        if code != 200 {
            let mut body = String::new();
            let _ = reader.read_to_string(&mut body);
            return Err((
                code,
                serde_json::from_str(body.trim()).unwrap_or(Value::Null),
            ));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut id, mut event, mut data): (Option<u64>, String, String) =
                (None, String::new(), String::new());
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                let line = line.trim_end_matches(['\r', '\n']);
                if line.is_empty() {
                    if !event.is_empty() {
                        let f = Frame {
                            id,
                            event: std::mem::take(&mut event),
                            data: serde_json::from_str(&data).unwrap_or(Value::Null),
                        };
                        if tx.send(f).is_err() {
                            return;
                        }
                    }
                    id = None;
                    data.clear();
                } else if let Some(v) = line.strip_prefix("id: ") {
                    id = v.parse().ok();
                } else if let Some(v) = line.strip_prefix("event: ") {
                    event = v.to_string();
                } else if let Some(v) = line.strip_prefix("data: ") {
                    data.push_str(v);
                } else if line.starts_with(':') {
                    // A comment line: the server's heartbeat. Surfaced as a
                    // frame so tests can wait for it.
                    let _ = tx.send(Frame {
                        id: None,
                        event: "ping".into(),
                        data: Value::Null,
                    });
                }
            }
        });
        Ok(Sse { rx, sock: s })
    }

    pub fn next(&self, within: Duration) -> Option<Frame> {
        self.rx.recv_timeout(within).ok()
    }

    /// Frames up to and including the first one `pred` accepts; panics on
    /// timeout, naming what arrived.
    pub fn until(&self, within: Duration, pred: impl Fn(&Frame) -> bool) -> Vec<Frame> {
        let deadline = Instant::now() + within;
        let mut got = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(f) => {
                    let done = pred(&f);
                    got.push(f);
                    if done {
                        return got;
                    }
                }
                Err(_) => panic!("timed out waiting for a frame; got {got:#?}"),
            }
        }
    }

    pub fn close(&self) {
        let _ = self.sock.shutdown(std::net::Shutdown::Both);
    }
}
