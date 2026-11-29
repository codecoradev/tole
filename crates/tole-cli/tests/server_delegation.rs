//! #994: a server session (`tole serve`, ACP) gets `delegate` and `discuss`
//! through the shared assembly, behind the same gates as every face.
//!
//! In process, with the setup the entrypoint installs from the owner's user
//! config: the roster of a server session, plan mode, the approval gate on each
//! tool, the delegation limits (the machine guard queues a spawn through a
//! server session and starts no process) and the discussion registry the
//! owner's routes read.

#![cfg(feature = "shell-tools")]

use serde_json::json;
use std::sync::Once;
use tole_core::approval::{AllowlistApprover, Verdict};
use tole_core::tool::Risk;

mod common;
use common::TestDir;

const TOOLS: [&str; 5] = [
    "delegate",
    "delegate_poll",
    "discuss",
    "discuss_status",
    "discuss_stop",
];

/// The owner's setup: a data dir of its own, and a disk guard no machine can
/// satisfy (`min_free_disk_mb` at its 16 TiB ceiling), so a spawn is queued
/// and never starts a process.
fn init() -> std::path::PathBuf {
    static ONCE: Once = Once::new();
    let data = std::env::temp_dir().join(format!("tole-server-deleg-{}", std::process::id()));
    ONCE.call_once(|| {
        std::fs::create_dir_all(&data).unwrap();
        // One process, one set of tests: a hermetic home and the provider
        // configuration the discussion tools need.
        std::env::set_var("CODECORA_HOME", &data);
        std::env::set_var("TOLE_BASE_URL", "http://127.0.0.1:9/v1");
        std::env::set_var("TOLE_MODEL", "m");
        std::env::set_var("TOLE_API_KEY", "sk-test-server-deleg");
        std::env::remove_var("TOLE_AGENT_DEPTH");
        std::env::remove_var("TOLE_DELEGATION_LOG");
        tole_cli::session_host::set_server_skills(
            tole_cli::session::assemble::ServerSkills::new(vec![], true).unwrap(),
        );
        tole_cli::session::owner_mcp::set(vec![]).unwrap();
        let cfg = tole_cli::config::Config {
            delegation: Some(tole_cli::config::DelegationConfig {
                min_free_disk_mb: Some(16 * 1024 * 1024),
                // The other checks pass on any machine, so disk is the reason.
                min_free_memory_mb: Some(1),
                max_load_per_cpu: Some(64.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        tole_cli::session::owner_delegation::set(tole_cli::delegate::Setup {
            cfg,
            data_dir: Some(data.join("tole")),
            ..Default::default()
        });
    });
    data
}

fn open(
    tag: &str,
    plan_mode: bool,
    allow: Vec<String>,
) -> (tole_cli::session_host::SessionState, TestDir) {
    init();
    let ws = TestDir::new(&format!("tole-server-deleg-{tag}"));
    let state = tole_cli::session_host::open_session(
        &format!("s-{tag}"),
        ws.to_str().unwrap(),
        false,
        plan_mode,
        AllowlistApprover::allow_only(allow.clone()),
        None,
        Some(&ws.join("sessions")),
        vec![],
        allow,
        tole_core::cancel::CancelToken::default(),
        None,
    )
    .unwrap();
    (state, ws)
}

#[test]
fn a_server_session_has_the_delegation_and_discussion_tools() {
    let (s, _ws) = open("roster", false, vec![]);
    for name in TOOLS {
        assert!(s.registry.get(name).is_some(), "{name} missing");
    }
    // The depth-1 aliases of `delegate` ride along, as on the CLI.
    assert!(s.registry.get("agent_start").is_some());
}

#[test]
fn a_plan_mode_session_has_none_of_them() {
    let (s, _ws) = open("plan", true, vec![]);
    for name in TOOLS
        .into_iter()
        .chain(["agent_start", "agent_poll", "cron_create"])
    {
        assert!(s.registry.get(name).is_none(), "{name} in plan mode");
    }
}

#[test]
fn every_call_is_an_approval_and_a_pattern_covers_only_its_own_tool() {
    let inputs = [
        ("delegate", json!({"task": "t"})),
        ("delegate_poll", json!({})),
        (
            "discuss",
            json!({"question": "q", "criteria": ["c"], "participants": ["a"]}),
        ),
        ("discuss_status", json!({})),
        ("discuss_stop", json!({"discussion": "a-1-1-0"})),
    ];
    let (none, _w1) = open("gate-none", false, vec![]);
    for (name, input) in &inputs {
        assert_eq!(none.registry.get(name).unwrap().risk(), Risk::Write);
        assert_eq!(
            none.registry.decide(name, input),
            Some(Verdict::Deny),
            "{name} must not run without the owner's approval"
        );
    }
    let (one, _w2) = open("gate-one", false, vec!["delegate".into()]);
    for (name, input) in &inputs {
        let want = if *name == "delegate" {
            Verdict::Allow
        } else {
            Verdict::Deny
        };
        assert_eq!(one.registry.decide(name, input), Some(want), "{name}");
    }
}

#[test]
fn the_machine_guard_queues_a_server_sessions_child_and_starts_no_process() {
    let data = init();
    let (s, ws) = open("guard", false, vec!["delegate".into()]);
    let out = s
        .registry
        .get("delegate")
        .unwrap()
        .execute(json!({"task": "look around", "mode": "consult"}))
        .unwrap();
    assert_eq!(out["queued"], json!(true), "{out}");
    assert!(out.get("agent").is_none(), "no process was started: {out}");
    assert!(
        out["queued_reason"].as_str().unwrap().contains("disk"),
        "{out}"
    );
    // The tree is in the owner's data dir, outside the session's workspace.
    let log = tole_cli::delegate::log_path(&data.join("tole"), &ws.canonicalize().unwrap())
        .expect("log path");
    assert!(log.is_file(), "{}", log.display());
    assert!(!ws.join(".tole-agents").exists());
    assert!(!ws.join("tole-agents").exists());
}

#[test]
fn a_discussion_a_session_drives_is_running_for_the_owners_routes() {
    let owner = tole_cli::discuss::owner::Owner::default();
    assert_eq!(owner.state("a-1-1-0", false), "interrupted");
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let own = std::sync::Mutex::new(std::collections::BTreeMap::new());
    tole_cli::discuss::owner::driven_by_session(&own, "a-1-1-0", &done);
    assert!(own.lock().unwrap().contains_key("a-1-1-0"));
    assert_eq!(owner.state("a-1-1-0", false), "running");
    assert!(owner.running("a-1-1-0"));
    assert_eq!(owner.state("a-1-1-0", true), "closed");
    assert!(!owner.running("a-1-1-1"));
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(owner.state("a-1-1-0", false), "interrupted");
}
