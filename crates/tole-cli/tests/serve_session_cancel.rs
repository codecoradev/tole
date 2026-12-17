//! Issue #178 follow-up (owner directive: serve follows the ACP design)
//! — REST `POST /sessions/{id}/cancel` end-to-end with the REAL `tole
//! serve` binary: a cancel that lands while a provider call is in
//! flight makes the blocked prompt respond `stopReason: "cancelled"`,
//! and the session accepts a follow-up prompt normally. Unknown
//! sessions 404.

// These tests spawn the real `tole acp`/`tole serve` binary, which only exists
// with the `shell-tools` feature (#349): the bare profile has no such face.
#![cfg(feature = "shell-tools")]

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::time::Duration;

mod common;

struct ServeProcess {
    child: Child,
    addr: String,
    token: String,
    /// Dropped after `Drop::drop` has killed `child`.
    _cwd: common::TestDir,
    /// Hermetic HOME (#993), dropped after `Drop::drop` has killed `child`.
    _home: common::TestDir,
}

impl ServeProcess {
    fn spawn(base_url: &str) -> Arc<Self> {
        Self::spawn_with(base_url, &[])
    }

    fn spawn_with(base_url: &str, env: &[(&str, &str)]) -> Arc<Self> {
        let cwd = common::TestDir::new("tole-serve-cancel");
        let home = common::TestDir::new("tole-serve-cancel-home");
        let token = "test-token-123".to_string();
        let (child, port) = common::spawn_listening(|port| {
            let mut cmd = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &home, &[]);
            cmd.args([
                "serve",
                "--port",
                &port.to_string(),
                "--workspace",
                cwd.to_string_lossy().as_ref(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .env_remove("TOLE_MEMORY")
            .env_remove("TOLE_MEMORY_NAMESPACE")
            .env_remove("TOLE_TRUST");
            cmd.env("TOLE_BASE_URL", base_url);
            cmd.env("TOLE_MODEL", "mock-model");
            cmd.env("TOLE_API_KEY", "sk-test");
            cmd.env("TOLE_SERVE_TOKEN", &token);
            for (k, v) in env {
                cmd.env(k, v);
            }
            cmd
        });
        let proc = Arc::new(Self {
            child,
            addr: format!("127.0.0.1:{port}"),
            token,
            _cwd: cwd,
            _home: home,
        });
        // The listener is up; also confirm the HTTP face answers.
        common::wait_until(common::WAIT, "serve to become healthy", || {
            matches!(proc.request("GET", "/health", ""), Some((200, _)))
        });
        proc
    }

    /// One HTTP request; returns (status, parsed JSON body). Handles
    /// both identity and chunked response framing (dechunked naively).
    fn request(&self, method: &str, path: &str, body: &str) -> Option<(u16, Value)> {
        let mut stream = std::net::TcpStream::connect(&self.addr).ok()?;
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.token,
            body.len()
        );
        stream.write_all(req.as_bytes()).ok()?;
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .ok()?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let n = stream.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let text = String::from_utf8_lossy(&buf);
        let code: u16 = text.split_whitespace().nth(1)?.parse().ok()?;
        let raw = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let chunked = text.to_lowercase().contains("transfer-encoding: chunked");
        let payload = if chunked {
            // Naive dechunk: drop the hex-size lines, keep payload lines.
            let mut out = String::new();
            for line in raw.split("\r\n") {
                let is_size = !line.is_empty()
                    && line.len() <= 8
                    && line.chars().all(|c| c.is_ascii_hexdigit());
                if !is_size {
                    out.push_str(line);
                }
            }
            out
        } else {
            raw.to_string()
        };
        let v: Value = serde_json::from_str(payload.trim()).unwrap_or(Value::Null);
        Some((code, v))
    }
}

impl ServeProcess {
    /// The server's workspace (its cwd), where its sessions are kept.
    fn dir(&self) -> &std::path::Path {
        &self._cwd
    }
}

impl Drop for ServeProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// Mock provider: a `DELAYED` prompt is held at a `Gate` until the test
// opens it; anything else answers immediately (fast follow-up turn).
//
// Convert a plain chat-completion reply into an SSE stream body
// (issue #196 phase 3 mocks).

fn completion_to_sse(reply: &Value) -> String {
    let mut out = String::new();
    let msg = &reply["choices"][0]["message"];
    let model = reply["model"].as_str().unwrap_or("mock");
    let mut chunk_of = |delta: Value| {
        let c = json!({
            "id": "chatcmpl-sse", "object": "chat.completion.chunk", "created": 1,
            "model": model,
            "choices": [{"index": 0, "delta": delta, "finish_reason": null}],
            "usage": null
        });
        out.push_str(&format!("data: {c}\n\n"));
    };
    if let Some(c) = msg["content"].as_str() {
        if !c.is_empty() {
            let (a, b) = c.split_at(c.len().div_ceil(2));
            chunk_of(json!({"content": a}));
            chunk_of(json!({"content": b}));
        }
    }
    if let Some(tcs) = msg["tool_calls"].as_array() {
        for (i, tc) in tcs.iter().enumerate() {
            let name = tc["function"]["name"].as_str().unwrap_or("");
            let args = tc["function"]["arguments"].as_str().unwrap_or("{}");
            let (a1, a2) = args.split_at(args.len().div_ceil(2));
            chunk_of(json!({"tool_calls": [{"index": i, "id": tc["id"],
                "function": {"name": name, "arguments": a1}}]}));
            chunk_of(json!({"tool_calls": [{"index": i,
                "function": {"arguments": a2}}]}));
        }
    }
    if !msg["tool_calls"].is_null() {
        out.push_str(&format!(
            "data: {}\n\n",
            json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}], "usage": null})
        ));
    }
    out.push_str(&format!(
        "data: {}\n\n",
        json!({"choices": [], "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}})
    ));
    out.push_str("data: [DONE]\n\n");
    out
}

fn sse_response(reply: &Value, streamed: bool) -> String {
    if streamed {
        let body = completion_to_sse(reply);
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
    } else {
        let data = reply.to_string();
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            data.len(),
            data
        )
    }
}

fn spawn_mock() -> (String, Arc<common::Gate>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let gate = common::Gate::new();
    let held = gate.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let gate = held.clone();
            std::thread::spawn(move || {
                let mut s = stream;
                let mut buf = Vec::new();
                let mut chunk = [0u8; 16384];
                let mut body = Value::Null;
                let mut streamed = false;
                let deadline = std::time::Instant::now() + Duration::from_secs(10);
                while std::time::Instant::now() < deadline {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    if n > 0 {
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        if let Ok(v) = serde_json::from_slice::<Value>(&buf[h + 4..]) {
                            streamed = v.get("stream").and_then(Value::as_bool) == Some(true);
                            body = v;
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let msgs = body["messages"].as_array().cloned().unwrap_or_default();
                let last_user = msgs
                    .iter()
                    .rev()
                    .find(|m| m["role"] == "user")
                    .and_then(|m| m["content"].as_str())
                    .unwrap_or("")
                    .to_string();
                if last_user.contains("DELAYED") {
                    gate.hold();
                }
                // #377: a transcript carrying the owner's soft interrupt
                // is answered differently, so the test can see the
                // steering reached the provider.
                let steered = msgs.iter().any(|m| {
                    m["content"]
                        .as_str()
                        .is_some_and(|c| c.contains("owner interrupt"))
                });
                let reply = json!({
                    "id": "chatcmpl-mock", "object": "chat.completion", "created": 1,
                    "model": "mock",
                    "choices": [{"index": 0, "message": {"role": "assistant",
                        "content": if steered { "STEERED" } else { "DONE" }}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                });
                let resp = sse_response(&reply, streamed);
                let _ = s.write_all(resp.as_bytes());
            });
        }
    });
    (format!("http://{addr}/v1"), gate)
}

#[test]
fn serve_cancel_mid_provider_settles_cancelled_and_resumable() {
    let (base, gate) = spawn_mock();
    let serve = ServeProcess::spawn(&base);

    // Create a session (workspace defaults to the server cwd).
    let (code, created) = serve
        .request("POST", "/sessions", "{}")
        .expect("create session");
    assert_eq!(code, 200, "{created}");
    let sid = created["sessionId"].as_str().unwrap().to_string();

    // Unknown session: 404.
    let (code, _) = serve.request("POST", "/sessions/nope/cancel", "").unwrap();
    assert_eq!(code, 404);

    // Start the DELAYED prompt on a background thread; it blocks at the
    // provider until the gate opens.
    let thread_serve = Arc::clone(&serve);
    let sid_clone = sid.clone();
    let prompt_thread = std::thread::spawn(move || {
        thread_serve.request(
            "POST",
            &format!("/sessions/{sid_clone}/prompt"),
            r#"{"text": "DELAYED mission"}"#,
        )
    });
    // Cancel while the provider call is in flight.
    gate.wait_entered();
    let (code, ack) = serve
        .request("POST", &format!("/sessions/{sid}/cancel"), "")
        .expect("cancel");
    assert_eq!(code, 200, "{ack}");
    assert_eq!(ack["cancelled"], json!(true));
    gate.open();

    // The blocked prompt settles "cancelled".
    let (pcode, presp) = prompt_thread.join().unwrap().expect("prompt response");
    assert_eq!(pcode, 200, "{presp}");
    assert_eq!(presp["stopReason"].as_str(), Some("cancelled"), "{presp}");

    // Follow-up prompt on the SAME session works normally.
    let (code, resp) = serve
        .request(
            "POST",
            &format!("/sessions/{sid}/prompt"),
            r#"{"text": "quick"}"#,
        )
        .expect("follow-up");
    assert_eq!(code, 200, "{resp}");
    assert_eq!(resp["stopReason"].as_str(), Some("end_turn"), "{resp}");
}

/// #377: `POST /sessions/{id}/interrupt` steers the in-flight turn without
/// cancelling it. The first (stale) answer is superseded, the next provider
/// call carries the attributed interrupt, and the prompt returns the
/// steered answer. Idle / unknown / malformed requests are refused.
#[test]
fn serve_soft_interrupt_steers_the_running_turn() {
    let (base, gate) = spawn_mock();
    let serve = ServeProcess::spawn(&base);
    let (code, created) = serve.request("POST", "/sessions", "{}").expect("create");
    assert_eq!(code, 200, "{created}");
    let sid = created["sessionId"].as_str().unwrap().to_string();
    let path = format!("/sessions/{sid}/interrupt");

    // Refusals: unknown session, idle session, bad bodies.
    let (code, _) = serve
        .request("POST", "/sessions/nope/interrupt", r#"{"text":"x"}"#)
        .unwrap();
    assert_eq!(code, 404);
    let (code, body) = serve.request("POST", &path, r#"{"text":"x"}"#).unwrap();
    assert_eq!(code, 409, "no turn running: {body}");
    let (code, _) = serve.request("POST", &path, "not json").unwrap();
    assert_eq!(code, 400);
    let (code, _) = serve.request("POST", &path, r#"{"nope":1}"#).unwrap();
    assert_eq!(code, 400);

    // A running turn (the first provider call is held at the gate).
    let thread_serve = Arc::clone(&serve);
    let sid_clone = sid.clone();
    let prompt = std::thread::spawn(move || {
        thread_serve.request(
            "POST",
            &format!("/sessions/{sid_clone}/prompt"),
            r#"{"text": "DELAYED mission"}"#,
        )
    });
    gate.wait_entered();
    let (code, _) = serve.request("POST", &path, r#"{"text":"   "}"#).unwrap();
    assert_eq!(code, 400, "blank text is refused, not queued");
    let (code, ack) = serve
        .request("POST", &path, r#"{"text":"prefer approach Y"}"#)
        .unwrap();
    assert_eq!(code, 202, "{ack}");
    assert_eq!(ack["queued"], json!(true));
    assert_eq!(ack["urgent"], json!(false));
    gate.open();

    let (pcode, presp) = prompt.join().unwrap().expect("prompt response");
    assert_eq!(pcode, 200, "{presp}");
    assert_eq!(presp["stopReason"].as_str(), Some("end_turn"), "{presp}");
    assert_eq!(presp["text"].as_str(), Some("STEERED"), "{presp}");
}

/// #211: `GET /sessions/{id}/status` gains an ADDITIVE `usage_report`
/// object; the pre-existing keys stay. A fresh session reports zero
/// steps and `null` for what was never measured; after a turn the real
/// provider's per-step wire split is there.
#[test]
fn serve_status_json_has_additive_usage_report() {
    let (base, _gate) = spawn_mock();
    let serve = ServeProcess::spawn(&base);
    let (_, created) = serve.request("POST", "/sessions", "{}").unwrap();
    let sid = created["sessionId"].as_str().unwrap().to_string();

    let (code, st) = serve
        .request("GET", &format!("/sessions/{sid}/status"), "")
        .unwrap();
    assert_eq!(code, 200, "{st}");
    assert_eq!(st["id"], json!(sid));
    assert!(st.get("entries").is_some() && st.get("busy").is_some());
    assert_eq!(st["usage_report"]["steps"], json!(0), "{st}");
    assert_eq!(st["usage_report"]["cached_tokens"], Value::Null, "{st}");
    assert_eq!(st["usage_report"]["wire"], Value::Null, "{st}");

    let (code, resp) = serve
        .request(
            "POST",
            &format!("/sessions/{sid}/prompt"),
            r#"{"text": "quick"}"#,
        )
        .unwrap();
    assert_eq!(code, 200, "{resp}");

    let (_, st) = serve
        .request("GET", &format!("/sessions/{sid}/status"), "")
        .unwrap();
    let r = &st["usage_report"];
    assert_eq!(r["steps"], json!(1), "{st}");
    assert_eq!(r["prompt_tokens"], json!(1), "{st}");
    assert_eq!(r["completion_tokens"], json!(1), "{st}");
    let first = &r["wire"]["first"];
    assert!(first["history_chars"].as_u64().unwrap() > 0, "{st}");
    assert!(first["prefix_chars"].as_u64().unwrap() > 0, "{st}");
    assert_eq!(r["wire"]["history_growth_per_step"], Value::Null, "{st}");
}

/// #573: `GET /sessions/{id}/status` carries model, effort, context window
/// and name, and they are what `tole status` shows for the same session.
#[test]
fn serve_status_fields_equal_tole_status() {
    let (base, _gate) = spawn_mock();
    let serve = ServeProcess::spawn_with(&base, &[("TOLE_CONTEXT_WINDOW", "128000")]);
    let (_, created) = serve.request("POST", "/sessions", "{}").unwrap();
    let sid = created["sessionId"].as_str().unwrap().to_string();
    let path = |a: &str| format!("/sessions/{sid}/{a}");

    // Idle and untouched: model known, everything else unknown (null).
    let (code, st) = serve.request("GET", &path("status"), "").unwrap();
    assert_eq!(code, 200, "{st}");
    assert_eq!(st["model"], json!("mock-model"), "{st}");
    assert_eq!(st["effort"], Value::Null, "{st}");
    assert_eq!(st["name"], Value::Null, "{st}");
    assert_eq!(st["stale"], json!(false), "{st}");
    assert!(st["snapshotAt"].as_u64().is_some(), "{st}");

    let (c, _) = serve
        .request("POST", &path("effort"), r#"{"effort":"high"}"#)
        .unwrap();
    assert_eq!(c, 200);
    let (c, _) = serve
        .request("POST", &path("name"), r#"{"name":"nightly"}"#)
        .unwrap();
    assert_eq!(c, 200);
    let (c, _) = serve
        .request("POST", &path("prompt"), r#"{"text":"quick"}"#)
        .unwrap();
    assert_eq!(c, 200);

    let (_, st) = serve.request("GET", &path("status"), "").unwrap();
    assert_eq!(st["model"], json!("mock-model"), "{st}");
    assert_eq!(st["effort"], json!("high"), "{st}");
    assert_eq!(st["name"], json!("nightly"), "{st}");
    assert_eq!(st["contextWindow"], json!(128000), "{st}");
    assert_eq!(st["contextUsed"], json!(1), "{st}");
    assert_eq!(st["stale"], json!(false), "{st}");

    // The same session through `tole status`.
    let home = common::TestDir::new("tole-serve-cancel-status-home");
    let out = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &home, &[])
        .args(["status", "-s"])
        .arg(serve.dir().join(".tole/sessions"))
        .arg(&sid)
        .env("TOLE_BASE_URL", &base)
        .env("TOLE_MODEL", "mock-model")
        .env("TOLE_API_KEY", "sk-test")
        .env("TOLE_CONTEXT_WINDOW", "128000")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "{text}");
    let snap = tole_cli::status::SessionStatus {
        model: st["model"].as_str().map(str::to_string),
        effort: st["effort"].as_str().map(str::to_string),
        last_prompt_tokens: st["contextUsed"].as_u64().unwrap(),
        window: st["contextWindow"].as_u64(),
        window_assumed: false,
        input_tokens: 0,
        output_tokens: 0,
        cached_tokens: 0,
        compactions: 0,
    };
    for line in [
        "model:   mock-model",
        "effort:  high",
        snap.context_line().as_str(),
    ] {
        assert!(
            text.lines().any(|l| l == line),
            "`tole status` lacks {line:?}:\n{text}"
        );
    }
}

/// #573: while a turn is held at the provider, the status route answers
/// promptly from the last-known snapshot and says so (`stale`), instead of
/// going blank; once the turn settles it is live again.
#[test]
fn serve_status_answers_from_a_snapshot_while_a_turn_runs() {
    let (base, gate) = spawn_mock();
    let serve = ServeProcess::spawn_with(&base, &[("TOLE_CONTEXT_WINDOW", "64000")]);
    let (_, created) = serve.request("POST", "/sessions", "{}").unwrap();
    let sid = created["sessionId"].as_str().unwrap().to_string();
    let status = format!("/sessions/{sid}/status");
    let (c, _) = serve
        .request(
            "POST",
            &format!("/sessions/{sid}/effort"),
            r#"{"effort":"low"}"#,
        )
        .unwrap();
    assert_eq!(c, 200);

    let thread_serve = Arc::clone(&serve);
    let sid_clone = sid.clone();
    let prompt = std::thread::spawn(move || {
        thread_serve.request(
            "POST",
            &format!("/sessions/{sid_clone}/prompt"),
            r#"{"text": "DELAYED mission"}"#,
        )
    });
    gate.wait_entered();

    // The turn is parked at the provider and holds the session. Every poll
    // answers within a second (the gate stays shut for the whole loop).
    for _ in 0..3 {
        let started = std::time::Instant::now();
        let (code, st) = serve.request("GET", &status, "").unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "status blocked on the turn"
        );
        assert_eq!(code, 200, "{st}");
        assert_eq!(st["busy"], json!(true), "{st}");
        assert_eq!(st["stale"], json!(true), "{st}");
        assert_eq!(st["entries"], Value::Null, "{st}");
        assert_eq!(st["model"], json!("mock-model"), "{st}");
        assert_eq!(st["effort"], json!("low"), "{st}");
        assert_eq!(st["contextWindow"], json!(64000), "{st}");
        assert!(st["snapshotAt"].as_u64().is_some(), "{st}");
    }
    gate.open();
    let (pcode, _) = prompt.join().unwrap().expect("prompt response");
    assert_eq!(pcode, 200);

    let (_, st) = serve.request("GET", &status, "").unwrap();
    assert_eq!(st["stale"], json!(false), "{st}");
    assert_eq!(st["busy"], json!(false), "{st}");
    assert_eq!(st["contextUsed"], json!(1), "{st}");
}
