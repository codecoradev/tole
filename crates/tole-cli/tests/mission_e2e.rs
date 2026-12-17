//! #199 `tole mission` — end-to-end with the REAL binary and a
//! content-driven mock: chaining, the completion marker, the verify
//! gate, and budget exhaustion that stays resumable.

mod common;
use common::TestDir;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Scripted by TURN COUNT (per session): turn 1 works (todo_write) and
/// does NOT complete; turn 2 completes (with the marker) — unless
/// `require_file` is set, in which case completion comes only on the
/// turn after the file exists (exercising the verify gate).
fn spawn_mock(require_file: std::path::PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let turns = Arc::new(AtomicUsize::new(0));
    let require_file = Arc::new(require_file);
    let t2 = Arc::clone(&turns);
    let rf0 = Arc::clone(&require_file);
    std::thread::spawn(move || {
        let require_file = rf0;
        for stream in listener.incoming().flatten() {
            let turns_conn = Arc::clone(&t2);
            let rf = Arc::clone(&require_file);
            std::thread::spawn(move || {
                let require_file = rf;
                let mut s = stream;
                let mut buf = Vec::new();
                let mut chunk = [0u8; 16384];
                let mut body = Value::Null;
                let mut streamed = false;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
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
                let has_tool_result = match msgs.iter().rposition(|m| m["role"] == "user") {
                    Some(i) => msgs[i + 1..].iter().any(|m| m["role"] == "tool"),
                    None => false,
                };
                let n = turns_conn.fetch_add(1, Ordering::SeqCst);
                let file_there = require_file.exists();
                let reply = if has_tool_result {
                    let done = !require_file.is_file_path_dummy() && file_there
                        || require_file.is_file_path_dummy() && n >= 2;
                    let text = if done {
                        format!("The mission is done.\n{MISSION_COMPLETE}")
                    } else {
                        "Work continues.".to_string()
                    };
                    json!({
                        "id": "c", "object": "chat.completion", "created": 1, "model": "mock",
                        "choices": [{"index": 0, "message": {"role": "assistant",
                            "content": text}, "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 2, "completion_tokens": 2, "total_tokens": 4}
                    })
                } else if n == 0 {
                    json!({
                        "id": "c", "object": "chat.completion", "created": 1, "model": "mock",
                        "choices": [{"index": 0, "message": {"role": "assistant",
                            "content": null,
                            "tool_calls": [{"id": "call_1", "type": "function",
                                "function": {"name": "todo_write", "arguments":
                                    "{\"todos\":[{\"content\":\"do the work\",\"status\":\"in_progress\"}]}"}}]},
                            "finish_reason": "tool_calls"}],
                        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                    })
                } else {
                    // Continuation turn: create the required file (if the
                    // scenario wants one), then let the NEXT turn complete.
                    if !require_file.is_file_path_dummy() && !file_there {
                        json!({
                            "id": "c", "object": "chat.completion", "created": 1, "model": "mock",
                            "choices": [{"index": 0, "message": {"role": "assistant",
                                "content": null,
                                "tool_calls": [{"id": "call_2", "type": "function",
                                    "function": {"name": "write_file", "arguments":
                                        "{\"path\":\"done.marker\",\"content\":\"ok\"}"}}]},
                                "finish_reason": "tool_calls"}],
                            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                        })
                    } else {
                        json!({
                            "id": "c", "object": "chat.completion", "created": 1, "model": "mock",
                            "choices": [{"index": 0, "message": {"role": "assistant",
                                "content": format!("Halfway there.\n{MISSION_COMPLETE}")},
                                "finish_reason": "stop"}],
                            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                        })
                    }
                };
                let resp = if streamed {
                    let msg = &reply["choices"][0]["message"];
                    let mut out = String::new();
                    if let Some(c) = msg["content"].as_str() {
                        for part in [c, ""] {
                            out.push_str(&format!(
                                "data: {}\n\n",
                                json!({"choices": [{"index": 0,
                                    "delta": {"content": part}, "finish_reason": null}]})
                            ));
                        }
                    }
                    if let Some(tcs) = msg["tool_calls"].as_array() {
                        for (i, tc) in tcs.iter().enumerate() {
                            out.push_str(&format!(
                                "data: {}\n\n",
                                json!({"choices": [{"index": 0, "delta": {"tool_calls": [
                                    {"index": i, "id": tc["id"], "function": {
                                        "name": tc["function"]["name"],
                                        "arguments": tc["function"]["arguments"]}}]},
                                    "finish_reason": null}]})
                            ));
                        }
                    }
                    out.push_str(&format!(
                        "data: {}\n\n",
                        json!({"choices": [], "usage": {"prompt_tokens": 1,
                               "completion_tokens": 1, "total_tokens": 2,
                               "prompt_tokens_details": {"cached_tokens": 1}}})
                    ));
                    out.push_str("data: [DONE]\n\n");
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        out.len(), out
                    )
                } else {
                    let data = reply.to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        data.len(), data
                    )
                };
                let _ = s.write_all(resp.as_bytes());
            });
        }
    });
    format!("http://{addr}/v1")
}

// Helper for the mock's scenario switch (clippy-friendly, no magic bool).
trait FileProbe {
    fn is_file_path_dummy(&self) -> bool;
}
impl FileProbe for std::path::Path {
    fn is_file_path_dummy(&self) -> bool {
        self.as_os_str() == "NONE"
    }
}

const MISSION_COMPLETE: &str = "MISSION_COMPLETE";

fn run_tole(env: &[(&str, &str)], args: &[&str]) -> (String, String, i32) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tole"));
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // No `cora` or `uteke` of the developer's machine (#993); a test that
        // wants its own PATH sets it in `env`, applied below.
        .env("PATH", common::path_without_sibling_binaries())
        .env_remove("TOLE_MEMORY")
        .env_remove("TOLE_MEMORY_NAMESPACE")
        .env_remove("TOLE_SYSTEM_PROMPT")
        .env_remove("TOLE_TRUST")
        .env_remove("TOLE_AGENT_DEPTH")
        .env_remove("TOLE_STREAM");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("run tole");
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

fn temp_dir(tag: &str) -> TestDir {
    TestDir::new(&format!("tole-mission-{tag}"))
}

/// The happy chain: turn 1 works, continuation completes, the durable
/// summary register lands, and `tole status` shows a resumable session.
#[test]
fn mission_chains_to_completion_with_summary() {
    let base = spawn_mock("NONE".into());
    let dir = temp_dir("chain");
    let env = [
        ("TOLE_BASE_URL".to_string(), base),
        ("TOLE_MODEL".to_string(), "mock-model".to_string()),
        ("TOLE_API_KEY".to_string(), "sk-test".to_string()),
    ];
    let env_ref: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let sessions = dir.join("sessions");
    let (out, err, code) = run_tole(
        &env_ref,
        &[
            "mission",
            "-s",
            sessions.to_str().unwrap(),
            "--yes",
            "--max-steps",
            "12",
            "accomplish the thing",
        ],
    );
    assert_eq!(code, 0, "mission failed: {err}");
    assert!(out.contains("status: complete"), "{out}");
    assert!(out.contains("turns: 2"), "expected 2 chained turns: {out}");

    // Durable summary: the session's mission register is visible in the
    // replay — `tole status` still reports a clean session.
    let (status_out, status_err, status_code) = run_tole(
        &env_ref,
        &[
            "status",
            "-s",
            sessions.to_str().unwrap(),
            out.lines()
                .find_map(|l| l.strip_prefix("mission: "))
                .unwrap_or_default(),
        ],
    );
    assert_eq!(status_code, 0, "{status_err}");
    assert!(!status_out.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The verify gate: the model's completion marker alone is NOT enough —
/// the mission continues until `--verify` exits 0.
#[test]
fn verify_gate_overrides_the_completion_marker() {
    let dir = temp_dir("verify");
    let base = spawn_mock(dir.join("done.marker"));
    // `verify` is sandboxed by default (#748) and runs in the process's
    // working directory, not `--workspace`; this tests the gate, so it opts out.
    // Its own TestDir (removed on drop, also on a panic), not a sibling of `dir`
    // that nothing owns (#781: that one was left behind on every run).
    let home_dir = temp_dir("verify-home");
    let home = home_dir.join("home");
    std::fs::create_dir_all(home.join("tole")).unwrap();
    std::fs::write(
        home.join("tole/config.toml"),
        "[sandbox.consumers]\nverify = \"off\"\n",
    )
    .unwrap();
    let env = [
        ("CODECORA_HOME".to_string(), home.display().to_string()),
        ("TOLE_BASE_URL".to_string(), base),
        ("TOLE_MODEL".to_string(), "mock-model".to_string()),
        ("TOLE_API_KEY".to_string(), "sk-test".to_string()),
    ];
    let env_ref: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let sessions = dir.join("sessions");
    let (out, err, code) = run_tole(
        &env_ref,
        &[
            "mission",
            "-s",
            sessions.to_str().unwrap(),
            "--workspace",
            dir.to_str().unwrap(),
            "--yes",
            "--verify",
            &format!("test -f {}", dir.join("done.marker").display()),
            "make the marker",
        ],
    );
    assert_eq!(code, 0, "mission failed: {err}");
    assert!(out.contains("status: complete"), "{out}");
    assert!(
        dir.join("done.marker").exists(),
        "the work must have happened"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Stop gates (`--on-turnend`) need the shell-tools feature; the probes
// read /proc and run `#!/bin/sh` scripts, so they are unix-only.
#[cfg(all(unix, feature = "shell-tools"))]
const PROVIDER_KEY: &str = "sk-mission-provider-key-0123456789";
#[cfg(all(unix, feature = "shell-tools"))]
const GH_TOKEN: &str = "ghp_missionGithubToken0123456789";

/// A hermetic `tole` command in `dir` with the two secrets in its
/// environment. Root reads every process's /proc files whatever tole does,
/// so under root tole runs as `nobody`: the guard is about same-user
/// children.
#[cfg(all(unix, feature = "shell-tools"))]
#[allow(unsafe_code)] // SAFETY: test-only libc call on a path or descriptor the test owns.
fn secret_holding_tole(dir: &std::path::Path, base: &str, args: &[&str]) -> Command {
    let home = dir.join("home");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tole"));
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .env("PATH", common::path_without_sibling_binaries())
        .env_remove("TOLE_MEMORY")
        .env_remove("TOLE_MEMORY_NAMESPACE")
        .env_remove("TOLE_SYSTEM_PROMPT")
        .env_remove("TOLE_TRUST")
        .env_remove("TOLE_AGENT_DEPTH")
        .env_remove("TOLE_STREAM")
        .env("CODECORA_HOME", &home)
        .env("HOME", &home)
        .env("TOLE_BASE_URL", base)
        .env("TOLE_MODEL", "mock-model")
        .env("TOLE_API_KEY", PROVIDER_KEY)
        .env("GITHUB_TOKEN", GH_TOKEN);
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        use std::os::unix::process::CommandExt;
        let _ = Command::new("chmod")
            .args(["-R", "a+rwX"])
            .arg(dir)
            .status();
        // SAFETY: only async-signal-safe calls between fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setgroups(0, std::ptr::null()) != 0
                    || libc::setgid(65534) != 0
                    || libc::setuid(65534) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    cmd
}

/// A mission whose verify command, and a `tole run` whose turn-end stop
/// gate, record what they can see: their own environment and tole's
/// (`/proc/$PPID/environ`). `user_config` is the hermetic user config.
/// Returns [verify env, tole's environ read by verify, gate env, tole's
/// environ read by the gate].
#[cfg(all(unix, feature = "shell-tools"))]
fn children_see(tag: &str, user_config: &str) -> [String; 4] {
    let dir = temp_dir(tag);
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("tole")).unwrap();
    // `verify` and `turnend` are sandboxed by default (#748); these probes
    // write outside the workspace and test the environment scrub, not the
    // sandbox, so they opt out.
    std::fs::write(
        home.join("tole/config.toml"),
        format!("[sandbox.consumers]\nverify = \"off\"\nturnend = \"off\"\n{user_config}"),
    )
    .unwrap();
    let probe = |name: &str| {
        format!(
            "printenv > {d}/{name}_env.txt; \
             tr '\\0' '\\n' < /proc/$PPID/environ > {d}/{name}_proc.txt; true",
            d = dir.display()
        )
    };
    let gate = dir.join("gate.sh");
    common::write_executable(&gate, format!("#!/bin/sh\n{}\n", probe("gate")));
    let sessions = dir.join("sessions");
    let (s, w, g) = (
        sessions.to_str().unwrap(),
        dir.to_str().unwrap(),
        gate.to_str().unwrap(),
    );
    let verify = probe("verify");
    let mission = ["mission", "-s", s, "--workspace", w, "--yes"];
    let mission = [&mission[..], &["--verify", &verify, "do it"]].concat();
    let run = [
        "run",
        "-s",
        s,
        "--workspace",
        w,
        "--allow",
        "todo_write",
        "--on-turnend",
        g,
        "do it",
    ];
    for args in [&mission[..], &run[..]] {
        let base = spawn_mock("NONE".into());
        let out = secret_holding_tole(&dir, &base, args)
            .output()
            .expect("run tole");
        assert!(
            out.status.success(),
            "{args:?} failed: {}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
    let seen = [
        "verify_env.txt",
        "verify_proc.txt",
        "gate_env.txt",
        "gate_proc.txt",
    ]
    .map(read);
    assert!(!seen[0].is_empty(), "the verify command ran");
    assert!(!seen[2].is_empty(), "the stop gate ran");
    let _ = std::fs::remove_dir_all(&dir);
    seen
}

/// #676 and #675: the verify command and the stop gates run code the agent
/// wrote, unattended. By default they get no secret, and they cannot read
/// the secrets out of tole's own environment through /proc either.
#[test]
#[cfg(all(unix, feature = "shell-tools"))]
fn verify_and_stop_gates_get_no_secret_by_default() {
    let seen = children_see("noscrt", "");
    let what = [
        "verify env",
        "tole's environ read by verify",
        "gate env",
        "tole's environ read by the gate",
    ];
    for (what, seen) in what.iter().zip(&seen) {
        assert!(
            !seen.contains(PROVIDER_KEY),
            "{what} holds the provider key"
        );
        assert!(!seen.contains(GH_TOKEN), "{what} holds GITHUB_TOKEN");
    }
    assert!(
        seen[0].contains("TOLE_MODEL=mock-model"),
        "non-secret env stays"
    );
}

/// An explicit `[secrets]` grant to `verify` and `turnend` restores a token
/// for them, and only that token.
#[test]
#[cfg(all(unix, feature = "shell-tools"))]
fn a_secrets_grant_restores_a_token_for_verify_and_stop_gates() {
    let seen = children_see(
        "grant",
        "[secrets]\nGITHUB_TOKEN = { tools = [\"verify\", \"turnend\"] }\n",
    );
    for (what, seen) in [("verify env", &seen[0]), ("gate env", &seen[2])] {
        assert!(seen.contains(GH_TOKEN), "{what} lacks the granted token");
        assert!(
            !seen.contains(PROVIDER_KEY),
            "{what} holds the provider key"
        );
    }
}

/// Budget exhaustion: `--max-steps 1` settles after one turn with a
/// summary — and the session STAYS resumable (never a dead session).
#[test]
fn budget_exhaustion_settles_resumably() {
    let base = spawn_mock("NONE".into());
    let dir = temp_dir("budget");
    let env = [
        ("TOLE_BASE_URL".to_string(), base),
        ("TOLE_MODEL".to_string(), "mock-model".to_string()),
        ("TOLE_API_KEY".to_string(), "sk-test".to_string()),
    ];
    let env_ref: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let sessions = dir.join("sessions");
    let (out, err, code) = run_tole(
        &env_ref,
        &[
            "mission",
            "-s",
            sessions.to_str().unwrap(),
            "--yes",
            "--max-steps",
            "1",
            "impossible in one turn",
        ],
    );
    assert_ne!(
        code, 0,
        "budget exhaustion must exit nonzero (issue #253): {err}"
    );
    assert!(out.contains("status: exhausted_steps"), "{out}");
    // The session is a normal durable session: `resume` with a prompt
    // runs another turn and completes the mission.
    let session_id = out
        .lines()
        .find_map(|l| l.strip_prefix("mission: "))
        .expect("session id")
        .to_string();
    let (out2, err2, code2) = run_tole(
        &env_ref,
        &[
            "resume",
            "-s",
            sessions.to_str().unwrap(),
            &session_id,
            "continue the mission",
        ],
    );
    assert_eq!(code2, 0, "resume must work after exhaustion: {err2}");
    assert!(
        out2.contains("Halfway there") || out2.contains("done"),
        "the chained turn ran: {out2}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Issue #201: a token ceiling trips `exhausted_tokens`, and the
/// durable cost report (with tier + tool-call counts) is visible via
/// `tole status`.
#[test]
fn token_budget_and_cost_report_visible_in_status() {
    let base = spawn_mock("NONE".into());
    let dir = temp_dir("tokens");
    let env = [
        ("TOLE_BASE_URL".to_string(), base),
        ("TOLE_MODEL".to_string(), "mock-model".to_string()),
        ("TOLE_API_KEY".to_string(), "sk-test".to_string()),
    ];
    let env_ref: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let sessions = dir.join("sessions");
    let (out, err, code) = run_tole(
        &env_ref,
        &[
            "mission",
            "-s",
            sessions.to_str().unwrap(),
            "--yes",
            "--max-tokens",
            "1",
            "work until tokens run out",
        ],
    );
    assert_ne!(
        code, 0,
        "exhausted_tokens must exit nonzero (issue #253): {err}"
    );
    assert!(out.contains("status: exhausted_tokens"), "{out}");

    let session_id = out
        .lines()
        .find_map(|l| l.strip_prefix("mission: "))
        .expect("session id")
        .to_string();
    let (status_out, status_err, status_code) = run_tole(
        &env_ref,
        &["status", "-s", sessions.to_str().unwrap(), &session_id],
    );
    assert_eq!(status_code, 0, "{status_err}");
    assert!(
        status_out.contains("mission:"),
        "status must render the cost report: {status_out}"
    );
    assert!(
        status_out.contains("exhausted_tokens") && status_out.contains("tool_calls"),
        "the report carries status + per-tier counts: {status_out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// #211: the settle-time `fact/mission` register gains an additive
/// `cached_tokens`, and the budget-facing fields are unchanged: every
/// mock step reports prompt 1 + completion 1 (cached 1), so
/// `tokens_in_out == 2 * steps` and `cached_tokens == steps`.
#[test]
fn mission_register_reports_cached_tokens_without_touching_budget_fields() {
    let base = spawn_mock("NONE".into());
    let dir = temp_dir("cached");
    let env = [
        ("TOLE_BASE_URL".to_string(), base),
        ("TOLE_MODEL".to_string(), "mock-model".to_string()),
        ("TOLE_API_KEY".to_string(), "sk-test".to_string()),
    ];
    let env_ref: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let sessions = dir.join("sessions");
    let (out, err, code) = run_tole(
        &env_ref,
        &[
            "mission",
            "-s",
            sessions.to_str().unwrap(),
            "--yes",
            "--max-steps",
            "12",
            "accomplish the thing",
        ],
    );
    assert_eq!(code, 0, "mission failed: {err}");
    let session_id = out
        .lines()
        .find_map(|l| l.strip_prefix("mission: "))
        .expect("session id")
        .to_string();
    let (status_out, status_err, status_code) = run_tole(
        &env_ref,
        &["status", "-s", sessions.to_str().unwrap(), &session_id],
    );
    assert_eq!(status_code, 0, "{status_err}");
    let register: Value = serde_json::from_str(
        status_out
            .lines()
            .find_map(|l| l.strip_prefix("mission: "))
            .expect("mission register line"),
    )
    .expect("register is JSON");
    let steps = register["steps"].as_u64().unwrap();
    assert!(steps >= 2, "{register}");
    assert_eq!(register["tokens_in_out"], json!(2 * steps), "{register}");
    assert_eq!(register["cached_tokens"], json!(steps), "{register}");
    // The real binary also stores the wire split: the status block
    // renders it (first/last step, not n/a).
    assert!(
        status_out.contains(&format!("steps:   {steps}")),
        "{status_out}"
    );
    assert!(status_out.contains("first step:"), "{status_out}");
    assert!(status_out.contains("(hit rate 100.0%)"), "{status_out}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A stand-in `cora` that speaks just enough MCP over stdio (`cora mcp`) to
/// list the two review tools, so the auto-preset attaches them.
#[cfg(all(unix, feature = "mcp"))]
fn fake_cora_dir(dir: &std::path::Path) -> std::path::PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let script = r#"#!/usr/bin/env python3
import json, sys
def reply(i, result=None, error=None):
    m = {"jsonrpc": "2.0", "id": i}
    m["error" if error else "result"] = error or result
    sys.stdout.write(json.dumps(m) + "\n"); sys.stdout.flush()
for line in sys.stdin:
    try:
        r = json.loads(line)
    except Exception:
        continue
    i, m = r.get("id"), r.get("method")
    if i is None:
        continue
    if m == "initialize":
        reply(i, {"protocolVersion": r["params"]["protocolVersion"],
                  "capabilities": {"tools": {}}, "serverInfo": {"name": "cora", "version": "0"}})
    elif m == "tools/list":
        schema = {"type": "object", "properties": {"diff": {"type": "string"}}}
        reply(i, {"tools": [
            {"name": "cora_review_prepare", "description": "prepare", "inputSchema": schema},
            {"name": "cora_review_finalize", "description": "finalize", "inputSchema": schema}]})
    else:
        reply(i, error={"code": -32601, "message": "method not found"})
"#;
    let path = bin.join("cora");
    common::write_executable(&path, script);
    bin
}

#[cfg(all(unix, feature = "mcp"))]
/// #599: the owner's approval of the fake `cora` server (its exact tool
/// manifest and version) in the user plugin lock of `home`, so the guard
/// lets it register in an unattended run.
fn approve_fake_cora(home: &std::path::Path) {
    use tole_core::plugin_lock::{manifest_hash, LockEntry, Lockfile, ManifestTool, LOCK_FILE};
    let s = json!({"type": "object", "properties": {"diff": {"type": "string"}}});
    let tools: Vec<ManifestTool> = ["prepare", "finalize"]
        .iter()
        .map(|d| ManifestTool {
            name: format!("cora_review_{d}"),
            description: d.to_string(),
            input_schema: s.clone(),
        })
        .collect();
    let entry = LockEntry {
        source: "stdio:cora mcp".into(),
        version: "0".into(),
        manifest_hash: manifest_hash(&tools),
        ..Default::default()
    };
    let lock = Lockfile {
        servers: [("cora".to_string(), entry)].into(),
        ..Default::default()
    };
    lock.save(&home.join("tole").join(LOCK_FILE)).unwrap();
}

/// #536: a mission builds its registry like `run`, so with `cora` on PATH it
/// has the review tools; its PINNED prompt must then name the review flow
/// (it used not to), and without the tools it must not. Needs the `mcp`
/// feature: the `cora mcp` auto-preset does not exist in a build without it.
#[cfg(all(unix, feature = "mcp"))]
#[test]
fn mission_prompt_names_the_cora_review_flow_when_cora_is_attached() {
    let base = spawn_mock("NONE".into());
    let dir = temp_dir("review");
    let bin = fake_cora_dir(&dir);
    // The fake `cora` first, then a PATH without the developer's own `cora`
    // and `uteke` (#993): the review tools come from the fake and nothing else.
    let path = format!(
        "{}:{}",
        bin.display(),
        common::path_without_sibling_binaries().to_string_lossy()
    );
    let home = dir.join("home");
    let env = [
        ("TOLE_BASE_URL".to_string(), base),
        ("TOLE_MODEL".to_string(), "mock-model".to_string()),
        ("TOLE_API_KEY".to_string(), "sk-test".to_string()),
        ("PATH".to_string(), path),
        ("CODECORA_HOME".to_string(), home.display().to_string()),
    ];
    let env_ref: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();

    let pinned = |extra: &[&str], tag: &str| -> String {
        let sessions = dir.join(tag);
        let mut args = vec![
            "mission",
            "-s",
            sessions.to_str().unwrap(),
            "--yes",
            "--max-steps",
            "12",
        ];
        args.extend_from_slice(extra);
        args.push("accomplish the thing");
        let (_out, err, code) = run_tole(&env_ref, &args);
        assert_eq!(code, 0, "mission failed: {err}");
        let file = std::fs::read_dir(&sessions)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().ends_with(".jsonl"))
            .expect("session file");
        std::fs::read_to_string(file.path()).unwrap()
    };

    // #599: unapproved, the server is unavailable to an unattended mission:
    // no review tools, and a note naming the remedy.
    let sessions = dir.join("unapproved");
    let (_out, err, code) = run_tole(
        &env_ref,
        &[
            "mission",
            "-s",
            sessions.to_str().unwrap(),
            "--yes",
            "--max-steps",
            "12",
            "go",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("not approved in the plugin lock"), "{err}");
    let file = std::fs::read_dir(&sessions)
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().ends_with(".jsonl"))
        .unwrap();
    let log = std::fs::read_to_string(file.path()).unwrap();
    assert!(!log.contains("mcp_cora_cora_review_prepare"), "{log}");

    approve_fake_cora(&home);
    let with = pinned(&[], "with");
    assert!(
        with.contains("# Code review"),
        "review section pinned: {with}"
    );
    assert!(with.contains("mcp_cora_cora_review_prepare"), "{with}");
    assert!(
        with.contains("MISSION MODE"),
        "mission contract kept: {with}"
    );

    // Control: the same mission without the auto-preset has no review text.
    let without = pinned(&["--no-auto-mcp"], "without");
    assert!(!without.contains("# Code review"), "{without}");
    assert!(without.contains("MISSION MODE"), "{without}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// #593: how a mission ends is recorded for the skill curator. A completed
/// mission that loaded no skill is a baseline success; an exhausted one is a
/// baseline failure.
#[test]
fn a_mission_records_its_outcome_for_the_curator() {
    let dir = temp_dir("curator-outcome");
    let home = dir.join("home");
    // A user the curator has something to manage for: a draft was made.
    std::fs::create_dir_all(home.join("tole").join("skill-drafts")).unwrap();
    let ledger =
        tole_core::skill_curator::UsageLedger::new(home.join("tole").join("skill-usage.jsonl"));
    for (max_steps, goal) in [
        ("12", "accomplish the thing"),
        ("1", "impossible in one turn"),
    ] {
        let base = spawn_mock("NONE".into());
        let env = [
            ("TOLE_BASE_URL".to_string(), base),
            ("TOLE_MODEL".to_string(), "mock-model".to_string()),
            ("TOLE_API_KEY".to_string(), "sk-test".to_string()),
            ("CODECORA_HOME".to_string(), home.display().to_string()),
            ("HOME".to_string(), home.display().to_string()),
        ];
        let env_ref: Vec<(&str, &str)> =
            env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let sessions = dir.join(format!("sessions-{max_steps}"));
        run_tole(
            &env_ref,
            &[
                "mission",
                "-s",
                sessions.to_str().unwrap(),
                "--yes",
                "--max-steps",
                max_steps,
                goal,
            ],
        );
    }
    let s = ledger.summary();
    assert_eq!(
        (s.baseline.success, s.baseline.failure),
        (1, 1),
        "one complete and one exhausted mission: {s:?}"
    );
    assert!(s.skills.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1493: CLI `--allow` patterns MERGE into the profile's allow list
/// (union, deduped) instead of replacing it. Without `--yes` — nothing
/// auto-allowed — the mission still completes: `write_file` comes from
/// the profile list even though it is absent from the flags (a short
/// `--allow` list used to stall the mission at `ApprovalRequired`), and
/// the effective merged list is printed at mission start.
#[test]
fn cli_allow_merges_into_the_profile_allow_list() {
    let dir = temp_dir("allow-merge");
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("tole")).unwrap();
    std::fs::write(
        home.join("tole/config.toml"),
        "[profiles.coder]\nallow = [\"write_*\", \"todo_write\"]\n",
    )
    .unwrap();
    // A workspace that does NOT overlap the tole data dir: an overlap
    // would disable write_file outright (data-dir guard, unrelated here).
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let marker = work.join("done.marker");
    let base = spawn_mock(marker.clone());
    let env = [
        ("TOLE_BASE_URL".to_string(), base),
        ("TOLE_MODEL".to_string(), "mock-model".to_string()),
        ("TOLE_API_KEY".to_string(), "sk-test".to_string()),
        ("CODECORA_HOME".to_string(), home.display().to_string()),
        ("HOME".to_string(), home.display().to_string()),
        ("TOLE_NO_UPDATE_CHECK".to_string(), "1".to_string()),
    ];
    let env_ref: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let sessions = dir.join("sessions");
    // `edit_file` comes only from the flags; without the fix the effective
    // list would be exactly ["edit_file"] and write_file would be denied
    // (headless: Ask collapses to Deny) — the mission would stall.
    let (out, err, code) = run_tole(
        &env_ref,
        &[
            "mission",
            "-s",
            sessions.to_str().unwrap(),
            "--workspace",
            work.to_str().unwrap(),
            "--profile",
            "coder",
            "--allow",
            "edit_file",
            "--max-steps",
            "12",
            "accomplish the thing",
        ],
    );
    assert_eq!(code, 0, "mission must not stall on an approval: {err}");
    assert!(out.contains("status: complete"), "{out}");
    // The tool call really ran (no approval prompt, no denial).
    assert!(marker.exists(), "write_file executed without approval");
    // One line of the effective merged list, profile entries first,
    // flag extras after: no duplicate todo_write either way.
    assert!(
        err.contains("tole: effective allow patterns (3): write_*, todo_write, edit_file"),
        "{err}"
    );
    // Duplicate patterns between the profile and the flags are deduped:
    // repeating todo_write still yields the same three patterns.
    std::fs::remove_file(&marker).unwrap();
    let sessions2 = dir.join("sessions-dedup");
    let (out, err, code) = run_tole(
        &env_ref,
        &[
            "mission",
            "-s",
            sessions2.to_str().unwrap(),
            "--workspace",
            work.to_str().unwrap(),
            "--profile",
            "coder",
            "--allow",
            "todo_write",
            "--allow",
            "edit_file",
            "--max-steps",
            "12",
            "accomplish the thing",
        ],
    );
    assert_eq!(code, 0, "deduped run failed: {err}");
    assert!(out.contains("status: complete"), "{out}");
    assert!(
        err.contains("tole: effective allow patterns (3): write_*, todo_write, edit_file"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
