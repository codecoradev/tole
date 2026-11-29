//! #994 end to end, with the REAL `tole serve` and a scripted provider: a model
//! on a server session delegates; the start is an approval of the owner; the
//! child it starts is a `tole mission` of the server whose own Write request
//! reaches `GET /approvals` (`dap-*`); a read-only device token cannot answer
//! it and the full token can, and then the child proceeds. A `--plan-mode`
//! server registers no delegation tool.

#![cfg(feature = "shell-tools")]

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};
use tole_cli::serve_support::device_tokens::Scope;

mod common;
mod serve_harness;
use serve_harness::raw::{device_token, json_of, raw, status_of};
use serve_harness::{home_of, new_session, workspace_dir, Serve};

const FILE: &str = "delegated.txt";
const CONTENT: &str = "written by the delegated child\n";
const TOOLS: [&str; 5] = [
    "delegate",
    "delegate_poll",
    "discuss",
    "discuss_status",
    "discuss_stop",
];

/// The provider. A request that lists `delegate_report` is a delegated child
/// (only a child has that tool): its first step writes `FILE`, then it
/// completes. Any other conversation asking to `DELEGATE` calls `delegate`
/// once; one asking `LIST_TOOLS` is answered with its tool names.
fn spawn_mock() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || answer(stream));
        }
    });
    format!("http://{addr}/v1")
}

fn read_body(s: &mut std::net::TcpStream) -> Value {
    let (mut buf, mut chunk) = (Vec::new(), [0u8; 16384]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let n = s.read(&mut chunk).unwrap_or(0);
        buf.extend_from_slice(&chunk[..n]);
        if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            if let Ok(v) = serde_json::from_slice::<Value>(&buf[h + 4..]) {
                return v;
            }
        }
        if n == 0 {
            break;
        }
    }
    Value::Null
}

fn answer(mut s: std::net::TcpStream) {
    let body = read_body(&mut s);
    let names: Vec<String> = body["tools"]
        .as_array()
        .map(|t| {
            t.iter()
                .filter_map(|t| t["function"]["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let msgs = body["messages"].as_array().cloned().unwrap_or_default();
    let last_user = msgs.iter().rposition(|m| m["role"] == "user");
    let result_seen = last_user.is_some_and(|i| msgs[i + 1..].iter().any(|m| m["role"] == "tool"));
    let all = body.to_string();
    let child = names.iter().any(|n| n == "delegate_report");
    let call: Option<(&str, String)> = if child && !result_seen {
        let args = json!({"path": FILE, "content": CONTENT});
        Some(("write_file", args.to_string()))
    } else if !child && all.contains("DELEGATE") && !result_seen {
        let args = json!({"task": "write the file", "mode": "execute"});
        Some(("delegate", args.to_string()))
    } else {
        None
    };
    let text = if child {
        "done\nMISSION_COMPLETE".to_string()
    } else if all.contains("LIST_TOOLS") {
        format!("TOOLS:{}", names.join(","))
    } else {
        "ok".to_string()
    };
    let usage = json!({"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2});
    let resp = if body["stream"].as_bool() == Some(true) {
        let delta = match &call {
            Some((n, a)) => json!({"tool_calls": [{"index": 0, "id": "call_1",
                "function": {"name": n, "arguments": a}}]}),
            None => json!({"content": text}),
        };
        let out = format!(
            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({"choices": [{"index": 0, "delta": delta, "finish_reason": null}]}),
            json!({"choices": [], "usage": usage})
        );
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}",
            out.len()
        )
    } else {
        let message = match &call {
            Some((n, a)) => json!({"role": "assistant", "content": null, "tool_calls": [{
                "id": "call_1", "type": "function", "function": {"name": n, "arguments": a}}]}),
            None => json!({"role": "assistant", "content": text}),
        };
        let data = json!({"id": "c", "object": "chat.completion", "created": 1, "model": "mock",
            "choices": [{"index": 0, "message": message,
                "finish_reason": if call.is_some() { "tool_calls" } else { "stop" }}],
            "usage": usage})
        .to_string();
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
            data.len()
        )
    };
    let _ = s.write_all(resp.as_bytes());
}

/// The owner's user config: approvals of delegated children on, and a machine
/// guard any test machine passes.
const USER_CONFIG: &str = "[delegation]\napprovals = \"owner\"\napproval_secs = 120\n\
    min_free_memory_mb = 1\nchild_memory_mb = 1\nmin_free_disk_mb = 1\n\
    max_load_per_cpu = 64.0\nspawn_interval_secs = 1\n";

fn serve_with(base: &str, args: &[&str]) -> Serve {
    let dir = workspace_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let home = home_of(&dir).join("tole");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("config.toml"), USER_CONFIG).unwrap();
    Serve::spawn_in_env_args(base, dir, true, &[("TOLE_NO_UPDATE_CHECK", "1")], args)
}

fn bearer(t: &str) -> String {
    format!("Bearer {t}")
}

fn approvals(serve: &Serve) -> Vec<Value> {
    let (c, v) = serve.http("GET", "/approvals", None);
    assert_eq!(c, 200, "{v}");
    v["approvals"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_delegated_childs_approval_reaches_the_owner_and_only_a_full_token_answers_it() {
    let serve = serve_with(&spawn_mock(), &[]);
    let ro = bearer(&device_token(&serve, "watch", Scope::ReadOnly));
    let full = bearer(&device_token(&serve, "phone", Scope::Full));
    let session = new_session(&serve);

    // 1. Starting a child is the owner's approval, like any write.
    let (code, v) = serve.http(
        "POST",
        &format!("/sessions/{session}/prompt"),
        Some(&json!({"text": "please DELEGATE the work"}).to_string()),
    );
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["stopReason"], "approval_required", "{v}");
    let start = v["approval"]["id"].as_str().unwrap().to_string();
    assert!(start.starts_with("apr-"), "{start}");
    assert_eq!(v["approval"]["tool"], "delegate");
    assert!(
        !serve.dir.join(FILE).exists(),
        "nothing ran before the approval"
    );
    let (code, v) = serve.http(
        "POST",
        &format!("/approvals/{start}/decision"),
        Some(&json!({"decision": "allow"}).to_string()),
    );
    assert!(code == 200 || code == 202, "{code} {v}");

    // 2. The child's own request appears in the same list, as a delegation row.
    let req = common::wait_for(common::WAIT, "the child's approval request", || {
        approvals(&serve)
            .into_iter()
            .find(|a| a["source"] == "delegation")
    });
    let id = req["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("dap-"), "{id}");
    assert_eq!(req["tool"], "write_file");
    assert_eq!(req["status"], "pending");
    assert!(
        !serve.dir.join(FILE).exists(),
        "the child waits for the owner"
    );

    // 3. A read-only token reads the list and answers nothing.
    let (path, allow) = (
        format!("/approvals/{id}/decision"),
        json!({"decision": "allow", "confirm": id}).to_string(),
    );
    let list = raw(serve.port, "GET", "/approvals", Some(&ro), "");
    assert_eq!(status_of(&list), 200, "{list}");
    for body in [allow.as_str(), r#"{"decision":"deny"}"#] {
        let a = raw(serve.port, "POST", &path, Some(&ro), body);
        assert_eq!(status_of(&a), 403, "{a}");
        assert_eq!(json_of(&a)["error"], "this token is read-only");
    }
    assert!(
        approvals(&serve)
            .iter()
            .any(|a| a["id"] == id.as_str() && a["status"] == "pending"),
        "still pending after the read-only attempts"
    );
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !serve.dir.join(FILE).exists(),
        "{FILE} written without an answer"
    );

    // 4. The full token allows exactly this request, and the child proceeds.
    let a = raw(serve.port, "POST", &path, Some(&full), &allow);
    assert_eq!(status_of(&a), 200, "{a}");
    let written = common::wait_for(common::WAIT, "the child's file", || {
        std::fs::read_to_string(serve.dir.join(FILE)).ok()
    });
    assert_eq!(written, CONTENT);
    assert!(
        approvals(&serve).iter().all(|a| a["id"] != id.as_str()),
        "an answered request is no longer pending"
    );
}

#[test]
fn a_plan_mode_server_registers_no_delegation_tool_and_a_normal_one_does() {
    let base = spawn_mock();
    let tools_of = |args: &[&str]| -> String {
        let serve = serve_with(&base, args);
        let session = new_session(&serve);
        let (code, v) = serve.http(
            "POST",
            &format!("/sessions/{session}/prompt"),
            Some(&json!({"text": "LIST_TOOLS"}).to_string()),
        );
        assert_eq!(code, 200, "{v}");
        v.to_string()
    };
    let normal = tools_of(&[]);
    for t in TOOLS {
        assert!(normal.contains(t), "{t} is missing: {normal}");
    }
    let plan = tools_of(&["--plan-mode"]);
    assert!(plan.contains("TOOLS:"), "{plan}");
    for t in TOOLS.into_iter().chain(["agent_start", "agent_poll"]) {
        assert!(!plan.contains(t), "{t} on a plan-mode server: {plan}");
    }
}

/// Review round 1 (#994): a serve that is stopped with SIGTERM ends the
/// children its sessions started, instead of leaving them to run with their
/// allow list until their deadline.
#[test]
fn a_serve_that_is_stopped_ends_the_children_it_started() {
    let mut serve = serve_with(&spawn_mock(), &["--allow", "delegate"]);
    let session = new_session(&serve);
    // `--allow delegate` pre-authorizes the start: the turn runs the tool at once.
    let (code, v) = serve.http(
        "POST",
        &format!("/sessions/{session}/prompt"),
        Some(&json!({"text": "please DELEGATE the work"}).to_string()),
    );
    assert_eq!(code, 200, "{v}");
    // The child is up and parked at its own approval request.
    common::wait_for(common::WAIT, "the child's approval request", || {
        approvals(&serve)
            .into_iter()
            .find(|a| a["source"] == "delegation")
    });
    let log = tole_cli::delegate::log_path(
        &home_of(&serve.dir).join("tole"),
        &serve.dir.canonicalize().unwrap(),
    )
    .expect("the delegation log");
    let tree = tole_core::delegation::Delegation::open(tole_cli::ledger_file::FileStore::new(log))
        .unwrap();
    let lease = tree
        .nodes()
        .filter(|n| n.status == tole_core::delegation::NodeStatus::Running)
        .find_map(|n| n.lease)
        .expect("a running child");
    assert!(tole_cli::ledger_file::lease_alive(&lease), "the child runs");

    // SIGTERM to serve: it drains and exits, and the child goes with it.
    let pid = serve.child.id().to_string();
    assert!(std::process::Command::new("kill")
        .arg(&pid)
        .status()
        .unwrap()
        .success());
    let status = common::wait_exit(&mut serve.child, common::WAIT).expect("serve exits");
    assert!(status.success(), "{status:?}");
    common::wait_for(common::WAIT, "the child to end", || {
        (!tole_cli::ledger_file::lease_alive(&lease)).then_some(())
    });
}
