//! #994: a server session (`tole serve`, ACP) gets `delegate` and `discuss`
//! through the shared assembly, behind the same gates as every face.
//!
//! In process, with the setup the entrypoint installs from the owner's user
//! config: the roster of a server session, plan mode, the approval gate on each
//! tool, what a child inherits, the delegation limits (the machine guard queues
//! a spawn through a server session and starts no process).
//!
//! One `#[test]`: the setup is a process-wide cell (set once) and its data
//! directory is removed when the test ends, so no `tole-*` directory is left.

#![cfg(feature = "shell-tools")]

use serde_json::json;
use std::path::Path;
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
fn init(data: &Path) {
    // A hermetic home and the provider configuration the discussion tools need.
    std::env::set_var("CODECORA_HOME", data);
    std::env::set_var("TOLE_BASE_URL", "http://127.0.0.1:9/v1");
    std::env::set_var("TOLE_MODEL", "m");
    std::env::set_var("TOLE_API_KEY", "sk-test-server-deleg");
    std::env::remove_var("TOLE_AGENT_DEPTH");
    std::env::remove_var("TOLE_DELEGATION_LOG");
    tole_cli::session_host::set_server_skills(
        tole_cli::session::assemble::ServerSkills::new(vec![], true).unwrap(),
    );
    tole_cli::session::owner_mcp::set(vec![]).unwrap();
    // Only the disk check can queue a spawn: every other threshold is at zero.
    tole_cli::session::owner_delegation::set(tole_cli::delegate::Setup {
        thresholds: Some(tole_core::resource_guard::Thresholds {
            min_free_memory_mb: 0,
            child_memory_mb: 0,
            max_load_per_cpu: 1e9,
            min_free_disk_mb: 16 * 1024 * 1024,
            min_free_pids_percent: 0,
            spawn_interval_secs: 0,
            machine_max_live: 1024,
            child_nice: 0,
        }),
        data_dir: Some(data.join("tole")),
        ..Default::default()
    });
}

fn open(
    tag: &str,
    plan_mode: bool,
    allow: Vec<String>,
) -> (tole_cli::session_host::SessionState, TestDir) {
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

fn a_server_session_has_the_delegation_and_discussion_tools() {
    let (s, _ws) = open("roster", false, vec![]);
    for name in TOOLS {
        assert!(s.registry.get(name).is_some(), "{name} missing");
    }
    // The depth-1 aliases of `delegate` ride along, as on the CLI.
    assert!(s.registry.get("agent_start").is_some());
}

fn a_plan_mode_session_has_none_of_them() {
    let (s, _ws) = open("plan", true, vec![]);
    for name in TOOLS
        .into_iter()
        .chain(["agent_start", "agent_poll", "cron_create"])
    {
        assert!(s.registry.get(name).is_none(), "{name} in plan mode");
    }
}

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

fn the_machine_guard_queues_a_server_sessions_child_and_starts_no_process(data: &Path) {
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

/// What a child may inherit from a server session's allow list: nothing that
/// lets it start further children without an approval (review round 1, #994).
fn a_child_never_inherits_an_entry_that_starts_more_children() {
    let spawn_denies = ["!agent_start", "!delegate", "!discuss"];
    let inherited = |allow: &[&str]| {
        let allow: Vec<String> = allow.iter().map(|s| s.to_string()).collect();
        tole_cli::session::owner_delegation::inheritable(&allow)
    };
    // Any positive pattern that covers a spawning tool gets the three denies.
    for p in [
        "agent_start",
        "delegate",
        "discuss",
        "*",
        "agent_*",
        "d?l*",
        "delegate@workspace",
    ] {
        let got = inherited(&["write_file", p]);
        assert_eq!(got[..2], ["write_file".to_string(), p.to_string()], "{p}");
        for d in spawn_denies {
            assert!(got.iter().any(|g| g == d), "{p}: {d} missing in {got:?}");
        }
    }
    // A list that allows no spawning tool is handed on as it is, so the child
    // still asks the owner; a deny or a command pattern is not an allow.
    for list in [
        vec![
            "write_file",
            "run_command:delegate *",
            "!delegate",
            "delegate_poll",
        ],
        vec![],
    ] {
        let want: Vec<String> = list.iter().map(|s| s.to_string()).collect();
        assert_eq!(inherited(&list), want, "{list:?}");
    }
    // Through a real server session: the child's list the host records.
    let (s, _ws) = open(
        "inherit",
        false,
        vec!["agent_start".into(), "write_file".into()],
    );
    let out = s
        .registry
        .get("delegate")
        .unwrap()
        .execute(json!({"task": "look", "mode": "consult"}))
        .unwrap();
    let allow = out["allow"].as_array().expect("the child's allow list");
    assert!(allow.contains(&json!("write_file")), "{out}");
    for d in spawn_denies {
        assert!(allow.contains(&json!(d)), "the child must carry {d}: {out}");
    }
}

#[test]
fn server_sessions_delegate_behind_every_gate() {
    let data = TestDir::new("tole-server-deleg-data");
    init(&data);
    a_server_session_has_the_delegation_and_discussion_tools();
    a_plan_mode_session_has_none_of_them();
    every_call_is_an_approval_and_a_pattern_covers_only_its_own_tool();
    the_machine_guard_queues_a_server_sessions_child_and_starts_no_process(&data);
    a_child_never_inherits_an_entry_that_starts_more_children();
}
