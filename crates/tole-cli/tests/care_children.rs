//! Helpers of a served session follow its care (#1378): a child agent the
//! session delegates to and a cron job it creates are given the owner's allow
//! list only while the session is at `configured`. Below it they get the deny
//! entries and none of the owner's allow entries, so what they do asks. Missions and cron runs
//! build their own approver and keep the default (`configured`).

#![cfg(all(unix, feature = "shell-tools"))]

mod common;
use common::TestDir;
use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Value};
use tole_cli::approvals::care::{Care, CareHandle};
use tole_cli::approvals::{ApprovalQueue, QueueApprover};
use tole_cli::cron::{store, tool::CronCreateTool};
use tole_cli::delegate::{DelegateTool, Delegator, Setup};
use tole_core::approval::{Approver, ToolRequest, Verdict};
use tole_core::resource_guard::Thresholds;
use tole_core::tool::{Risk, Tool};

const OWNER: [&str; 3] = ["write_*", "run_command", "!run_command rm*"];

const CONFIG: &str = "[delegation]\ngoal_budget = 1000\ngoal_steps = 100\n\
    [profiles.coder]\nallow = [\"write_file\", \"run_command\"]\n";

/// A delegation host over a stand-in tole binary that only sleeps, on its own
/// data dir, sharing `care` with the session as the roster does.
fn host(dir: &Path, care: &CareHandle) -> Arc<Delegator> {
    let (ws, data) = (dir.join("ws"), dir.join("data"));
    std::fs::create_dir_all(&ws).unwrap();
    let bin = dir.join("fake-tole");
    common::write_executable(&bin, "#!/bin/sh\nsleep 20\n");
    let setup = Setup {
        cfg: tole_cli::config::parse(CONFIG, Path::new("user.toml")).unwrap(),
        base: None,
        home: None,
        data_dir: Some(data),
        probe: None,
        // The resource guard must never queue the stand-in: a queued helper
        // has no process, so the tests below (which end the process and wait
        // for the helper to settle) would depend on the machine's load, free
        // memory and CPU count. On one busy CPU the default load limit queued
        // it (the nightly "Tests on one CPU" job).
        thresholds: Some(Thresholds {
            spawn_interval_secs: 0,
            machine_max_live: 1024,
            max_load_per_cpu: f64::MAX,
            min_free_memory_mb: 0,
            child_memory_mb: 0,
            min_free_disk_mb: 0,
            min_free_pids_percent: 0,
            ..Thresholds::default()
        }),
    };
    let owner = OWNER.iter().map(|s| s.to_string()).collect();
    Delegator::for_session(bin, ws, false, owner, setup, &|_| None)
        .expect("a host")
        .with_care(care.clone())
}

fn delegate(h: &Arc<Delegator>, input: Value) -> Value {
    DelegateTool {
        name: "delegate",
        host: h.clone(),
    }
    .execute(input)
    .expect("the child starts")
}

fn kill_children(dir: &Path) {
    let _ = std::process::Command::new("pkill")
        .args(["-f", "--"])
        .arg(dir.join("fake-tole"))
        .status();
}

/// End the stand-in child `started` and wait until the host would call it gone,
/// so that a write lease it held cannot refuse the next one (the host settles a
/// child whose process is gone before it starts another). It asks what the host
/// asks: an exiting process loses its command line before it is a zombie, so
/// `pgrep -f` finds nothing while the lease still holds (#1592).
fn stop_child(dir: &Path, started: &Value) {
    let pid = started["pid"].as_u64().expect("a started child has a pid");
    let lease = tole_cli::ledger_file::lease_of(pid as u32);
    kill_children(dir);
    common::wait_until(common::WAIT, "the stand-in child to end", || {
        !tole_cli::ledger_file::lease_alive(&lease)
    });
}

#[test]
fn a_child_of_a_configured_session_inherits_the_owners_allow_list() {
    let dir = TestDir::new("tole-care-child-cfg");
    let care = CareHandle::default();
    let h = host(&dir, &care);
    let out = delegate(&h, json!({"task": "write a file"}));
    assert_eq!(out["allow"], json!(OWNER), "{out}");
    kill_children(&dir);
}

#[test]
fn a_child_of_an_ask_first_session_gets_no_allow_entry_only_the_denies() {
    let dir = TestDir::new("tole-care-child-ask");
    let care = CareHandle::new(Care::AskFirst);
    let h = host(&dir, &care);
    // Inherited, requested, and by profile: no way to bring an allow entry.
    for input in [
        json!({"task": "inherit"}),
        json!({"task": "request", "allow": ["write_file"]}),
        json!({"task": "profile", "profile": "coder"}),
    ] {
        let out = delegate(&h, input.clone());
        assert_eq!(out["allow"], json!(["!run_command rm*"]), "{input}: {out}");
        stop_child(&dir, &out);
    }
    kill_children(&dir);
}

/// The ceiling is read at spawn time: the same host hands a looser list to a
/// child started before the tightening and none after it, and the handle sees
/// the first child as unsettled (the care route refuses while it is).
#[test]
fn a_child_started_after_the_tightening_asks_and_one_started_before_is_seen() {
    let dir = TestDir::new("tole-care-child-late");
    let care = CareHandle::default();
    let h = host(&dir, &care);
    assert!(!care.children_unsettled(), "nothing was started");
    let before = delegate(&h, json!({"task": "before"}));
    assert_eq!(before["allow"], json!(OWNER));
    assert!(care.children_unsettled(), "a child is running or queued");
    stop_child(&dir, &before);
    care.narrow(Care::AskFirst).unwrap();
    let after = delegate(&h, json!({"task": "after"}));
    assert_eq!(after["allow"], json!(["!run_command rm*"]), "{after}");
    kill_children(&dir);
}

/// An evicted session that is resumed is a NEW host with a new handle and no
/// memory of the goal it began before, while the helper it started keeps running
/// with the allow list it had. The refusal must not depend on that memory: the
/// helper is still in the delegation log, and a helper whose process is gone is
/// settled, so it does not refuse for ever.
#[test]
fn a_resumed_session_still_sees_the_helper_it_started_before() {
    let dir = TestDir::new("tole-care-child-resume");
    let first = CareHandle::default();
    let h = host(&dir, &first);
    let out = delegate(&h, json!({"task": "long"}));
    assert_eq!(out["allow"], json!(OWNER), "{out}");
    drop(h); // evicted: the live map lets the host go, the helper runs on
    let resumed = CareHandle::default();
    let _h = host(&dir, &resumed);
    assert!(
        resumed.children_unsettled(),
        "a resumed session must read the helper it started as running"
    );
    stop_child(&dir, &out);
    assert!(
        !resumed.children_unsettled(),
        "a helper whose process is gone does not refuse for ever"
    );
}

/// The first file called `name` under `dir`, however deep.
fn find(dir: &Path, name: &str) -> Option<std::path::PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
        if p.is_dir() {
            if let Some(f) = find(&p, name) {
                return Some(f);
            }
        }
    }
    None
}

/// When the delegation log cannot be read the route cannot tell that a helper
/// has finished, so it must say a helper may be running, never that none is.
#[test]
fn an_unreadable_delegation_log_counts_as_a_running_helper() {
    let dir = TestDir::new("tole-care-child-log");
    let care = CareHandle::default();
    let h = host(&dir, &care);
    delegate(&h, json!({"task": "before"}));
    let log = find(&dir.join("data"), tole_cli::delegate::LOG_FILE).expect("the delegation log");
    std::fs::remove_file(&log).unwrap();
    std::fs::create_dir(&log).unwrap();
    assert!(
        care.children_unsettled(),
        "an unreadable log reads as running"
    );
    kill_children(&dir);
}

#[test]
fn a_cron_job_created_under_ask_first_holds_only_the_denies() {
    let (cron, work) = (
        TestDir::new("tole-care-cron"),
        TestDir::new("tole-care-work"),
    );
    let owner: Vec<String> = ["write_file", "!write_file:secret*"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let make = |care: &CareHandle, allow: Value| {
        CronCreateTool::new(Some(cron.to_path_buf()), work.to_path_buf(), owner.clone())
            .with_care(care.clone())
            .execute(json!({"schedule": "* * * * *", "prompt": "p", "allow": allow}))
    };
    let job_allow = |out: &Value| {
        let l = store::open_read(&cron).unwrap();
        let id = out["id"].as_str().unwrap();
        l.state().job(id).unwrap().job.extra["allow"].clone()
    };
    // At configured the job may hold what its creator holds.
    let ok = make(&CareHandle::default(), json!(["write_file"])).unwrap();
    assert_eq!(job_allow(&ok), json!(["write_file", "!write_file:secret*"]));
    // Under ask_first an allow entry is more than the creator holds, and an
    // empty request gets only the deny entry.
    let ask = CareHandle::new(Care::AskFirst);
    let err = make(&ask, json!(["write_file"])).unwrap_err();
    assert!(err.contains("creator"), "{err}");
    let none = make(&ask, json!([])).unwrap();
    assert_eq!(job_allow(&none), json!(["!write_file:secret*"]));
}

/// Missions and cron runs build their approver without a care handle: it is
/// the default (`configured`), so their owner-set allow list applies as before.
#[test]
fn an_approver_built_without_care_keeps_the_owners_allow_list() {
    let queue = ApprovalQueue::shared();
    let a = QueueApprover::new(vec!["write_file".into()], queue.clone(), "m-1", "/x".into());
    let input = json!({});
    let req = ToolRequest {
        tool: "write_file",
        risk: Risk::Write,
        input: &input,
        description: "w".into(),
        target: None,
        summary: None,
    };
    assert_eq!(a.decide(&req), Verdict::Allow);
    assert!(queue.list(Some("m-1")).is_empty(), "nothing was asked");
}
