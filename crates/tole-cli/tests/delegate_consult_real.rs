//! #994, review round 2, with the REAL `tole` binary: a `consult` child started
//! through `delegate` really runs, in plan mode (its tool list has no Write
//! tool), and a plain `tole mission --plan-mode` is still refused.
//!
//! A fake `tole` could not see this: `main.rs` refuses `mission --plan-mode`
//! unless the launch marks the process as a participant or a delegated child.
//! One `#[test]`: the provider and the home are process-wide environment.

#![cfg(all(feature = "shell-tools", unix))]

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tole_cli::delegate::{DelegateTool, Delegator, Setup};
use tole_core::tool::Tool;

mod common;
use common::TestDir;

type Seen = Arc<Mutex<Vec<Vec<String>>>>;

/// A provider that records the tool names of every request and completes the
/// mission at once.
fn spawn_mock() -> (String, Seen) {
    let seen: Seen = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let log = Arc::clone(&log);
            std::thread::spawn(move || answer(stream, &log));
        }
    });
    (format!("http://{addr}/v1"), seen)
}

fn answer(mut s: std::net::TcpStream, log: &Seen) {
    let (mut buf, mut chunk, mut body) = (Vec::new(), [0u8; 16384], Value::Null);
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
    let names = body["tools"]
        .as_array()
        .map(|t| {
            t.iter()
                .filter_map(|t| t["function"]["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    log.lock().unwrap().push(names);
    let text = "looked around\nMISSION_COMPLETE";
    let usage = json!({"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2});
    let resp = if body["stream"].as_bool() == Some(true) {
        let out = format!(
            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({"choices": [{"index": 0, "delta": {"content": text}, "finish_reason": null}]}),
            json!({"choices": [], "usage": usage})
        );
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}",
            out.len()
        )
    } else {
        let data = json!({"id": "c", "object": "chat.completion", "created": 1, "model": "mock",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": text},
                "finish_reason": "stop"}], "usage": usage})
        .to_string();
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
            data.len()
        )
    };
    let _ = s.write_all(resp.as_bytes());
}

/// Ends any child still running when the test ends, by a failed assertion too.
struct Reap;

impl Drop for Reap {
    fn drop(&mut self) {
        tole_cli::spawned::terminate_all();
    }
}

#[test]
fn a_consult_child_really_runs_in_plan_mode_and_a_plain_mission_stays_refused() {
    let dir = TestDir::new("tole-consult-real");
    let (home, root) = (dir.join("home"), dir.join("work"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let (base, seen) = spawn_mock();
    // The child is started by `delegate` from this process, so the hermetic
    // environment (a private home, no sibling tools, the mock provider) is this
    // process's.
    std::env::set_var("HOME", &home);
    std::env::set_var("CODECORA_HOME", &home);
    std::env::set_var("PATH", common::path_without_sibling_binaries());
    for v in [
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
    ] {
        std::env::remove_var(v);
    }
    for v in [
        "TOLE_AGENT_DEPTH",
        "TOLE_UNDER_SESSION",
        "TOLE_DELEGATION_LOG",
    ] {
        std::env::remove_var(v);
    }
    std::env::set_var("TOLE_BASE_URL", &base);
    std::env::set_var("TOLE_MODEL", "mock-model");
    std::env::set_var("TOLE_API_KEY", "sk-test");
    std::env::set_var("TOLE_NO_UPDATE_CHECK", "1");

    let setup = Setup {
        data_dir: Some(home.join("tole")),
        thresholds: Some(tole_core::resource_guard::Thresholds {
            min_free_memory_mb: 0,
            child_memory_mb: 0,
            max_load_per_cpu: 1e9,
            min_free_disk_mb: 0,
            min_free_pids_percent: 0,
            spawn_interval_secs: 0,
            machine_max_live: 1024,
            child_nice: 0,
        }),
        ..Setup::default()
    };
    let host = Delegator::for_session(
        env!("CARGO_BIN_EXE_tole").into(),
        root.canonicalize().unwrap(),
        false,
        vec![],
        setup,
        &|_| None,
    )
    .expect("a delegation host");
    let _reap = Reap;
    let out = DelegateTool {
        name: "delegate",
        host: Arc::new(host),
    }
    .execute(json!({"task": "look around", "mode": "consult"}))
    .unwrap();
    let lease = tole_cli::ledger_file::lease_of(out["pid"].as_u64().unwrap() as u32);

    // The child reached its model: it was not refused at start-up.
    let tools = common::wait_for(common::WAIT, "the consult child's first model call", || {
        seen.lock().unwrap().first().cloned()
    });
    assert!(tools.iter().any(|t| t == "read_file"), "{tools:?}");
    assert!(tools.iter().any(|t| t == "delegate_report"), "{tools:?}");
    // Nothing that changes the workspace. `todo_write` stays: it is the child's own
    // session task list (and still goes through its approver); `delegate_report`
    // is its one report.
    assert!(tools.iter().any(|t| t == "todo_write"), "{tools:?}");
    for write in [
        "write_file",
        "edit_file",
        "run_command",
        "delete_file",
        "git",
        "gh",
        "job_start",
        "cron_create",
        "skill_propose",
        "agent_start",
    ] {
        assert!(!tools.iter().any(|t| t == write), "{write} in {tools:?}");
    }
    common::wait_for(common::WAIT, "the child to finish", || {
        (!tole_cli::ledger_file::lease_alive(&lease)).then_some(())
    });

    // A plain mission in plan mode is refused, as before.
    let o = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &home, &[])
        .args(["mission", "--max-steps", "2", "--plan-mode", "look it up"])
        .current_dir(&root)
        .env("TOLE_BASE_URL", &base)
        .env("TOLE_MODEL", "mock-model")
        .env("TOLE_API_KEY", "sk-test")
        .env_remove("TOLE_DELEGATION_LOG")
        .env_remove("TOLE_DELEGATION_NODE")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!o.status.success(), "{text}");
    assert!(
        text.contains("--plan-mode has no meaning for a mission"),
        "{text}"
    );
}
