//! #994, review round 1: what a delegated child is launched as and what happens
//! to it when its server shuts down, with a fake `tole` that records its
//! arguments or just sleeps.
//!
//! - a `consult` child runs in plan mode (`consult never writes` is enforced by
//!   the missing Write tools, not by the model's good will); an `execute` child
//!   does not;
//! - `spawned::terminate_all` (what `tole serve` calls while it drains) ends the
//!   children this process started, once each, and only those that are still
//!   the same process: a pid of 0 or 1, a pid without a start time and a
//!   reused pid are never signalled; a leader that is gone leaves its group to
//!   be ended too;
//! - a `consult` child takes no `role`.
//!
//! The tests share the process-wide list of children, so they run one at a time
//! (`SERIAL`), and a child that outlives a failed assertion is ended by `Reap`.

#![cfg(all(feature = "shell-tools", unix))]

use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tole_cli::delegate::{DelegateTool, Delegator, Setup};
use tole_core::tool::Tool;

mod common;
use common::TestDir;

/// A fake `tole` with the given shell body.
fn fake_tole(dir: &Path, body: &str) -> PathBuf {
    let bin = dir.join("fake-tole");
    std::fs::write(&bin, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn tool(root: &Path, data: &Path, bin: PathBuf) -> DelegateTool {
    let setup = Setup {
        data_dir: Some(data.to_path_buf()),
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
    let host = Delegator::for_session(bin, root.to_path_buf(), false, vec![], setup, &|_| None)
        .expect("a delegation host");
    DelegateTool {
        name: "delegate",
        host: Arc::new(host),
    }
}

fn start(t: &DelegateTool, mode: &str) -> Value {
    t.execute(json!({"task": "look around", "mode": mode}))
        .unwrap()
}

static SERIAL: Mutex<()> = Mutex::new(());

/// Ends every recorded child when a test ends, by a failed assertion too.
struct Reap;

impl Drop for Reap {
    fn drop(&mut self) {
        tole_cli::spawned::terminate_all();
    }
}

/// Takes the lock, starts from an empty list, and ends the test's children
/// before the lock is released (the tuple drops `Reap` first).
fn serial() -> (Reap, std::sync::MutexGuard<'static, ()>) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    tole_cli::spawned::kill_all();
    (Reap, guard)
}

#[test]
fn a_consult_child_runs_in_plan_mode_and_an_execute_child_does_not() {
    let _serial = serial();
    let dir = TestDir::new("tole-deleg-children-argv");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    // The child writes its arguments where the test can read them.
    let bin = fake_tole(&dir, "printf '%s\\n' \"$@\" > \"$PWD/argv-$$\"");
    let t = tool(&root.canonicalize().unwrap(), &data, bin);
    let argv_of = |out: &Value| {
        let pid = out["pid"].as_u64().unwrap().to_string();
        let file = root.join(format!("argv-{pid}"));
        common::wait_for(common::WAIT, "the child's argv", || {
            std::fs::read_to_string(&file)
                .ok()
                .filter(|s| !s.is_empty())
        })
    };
    let consult = argv_of(&start(&t, "consult"));
    assert!(consult.lines().any(|l| l == "--plan-mode"), "{consult}");
    let execute = argv_of(&start(&t, "execute"));
    assert!(!execute.lines().any(|l| l == "--plan-mode"), "{execute}");
}

#[test]
fn a_consult_child_takes_no_role_because_plan_mode_has_no_handoff_tool() {
    let _serial = serial();
    let dir = TestDir::new("tole-deleg-children-role");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let t = tool(
        &root.canonicalize().unwrap(),
        &data,
        fake_tole(&dir, "exit 0"),
    );
    for role in ["explore", "verify"] {
        let e = t
            .execute(json!({"task": "look", "mode": "consult", "role": role}))
            .unwrap_err();
        assert!(e.contains("drop 'role'"), "{e}");
    }
    // The same role is fine for an execute child.
    t.execute(json!({"task": "look", "mode": "execute", "role": "explore"}))
        .unwrap();
}

#[test]
fn a_server_that_shuts_down_ends_the_children_it_started_once_each() {
    let _serial = serial();
    let dir = TestDir::new("tole-deleg-children-kill");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let bin = fake_tole(&dir, "exec sleep 30");
    let t = tool(&root.canonicalize().unwrap(), &data, bin);
    let pid = start(&t, "consult")["pid"].as_u64().unwrap() as u32;
    let lease = tole_cli::ledger_file::lease_of(pid);
    assert!(tole_cli::ledger_file::lease_alive(&lease), "the child runs");
    assert_eq!(tole_cli::spawned::terminate_all(), 1, "one SIGTERM");
    common::wait_for(common::WAIT, "the child to end", || {
        (!tole_cli::ledger_file::lease_alive(&lease)).then_some(())
    });
    // Once each: a later pass does not signal it again.
    assert_eq!(tole_cli::spawned::terminate_all(), 0);
}

#[test]
fn grandchildren_of_a_leader_that_is_gone_are_ended_too() {
    let _serial = serial();
    let dir = TestDir::new("tole-deleg-children-group");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    // The leader starts a grandchild in its group and exits at once.
    let bin = fake_tole(&dir, "sleep 30 &\necho $! > \"$PWD/grandchild-$$\"");
    let t = tool(&root.canonicalize().unwrap(), &data, bin);
    let out = start(&t, "consult");
    let pid = out["pid"].as_u64().unwrap();
    let file = root.join(format!("grandchild-{pid}"));
    let grandchild: u32 = common::wait_for(common::WAIT, "the grandchild's pid", || {
        std::fs::read_to_string(&file).ok()?.trim().parse().ok()
    });
    let leader = tole_cli::ledger_file::lease_of(pid as u32);
    common::wait_for(common::WAIT, "the leader to exit", || {
        tole_cli::ledger_file::leader_gone(&leader).then_some(())
    });
    let child = tole_cli::ledger_file::lease_of(grandchild);
    assert!(tole_cli::ledger_file::lease_alive(&child), "it runs on");
    assert!(tole_cli::spawned::terminate_all() >= 1);
    common::wait_for(common::WAIT, "the grandchild to end", || {
        (!tole_cli::ledger_file::lease_alive(&child)).then_some(())
    });
}

#[test]
fn a_lease_that_cannot_be_told_from_another_process_is_never_signalled() {
    let _serial = serial();
    // A child recorded with a pid of 0 or 1, or with no start time, is
    // ignored: `kill(-0)` would reach this very process group.
    // Its own group, as a delegated child's is, so a group signal would reach it.
    let bystander = std::process::Command::new("sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    struct Kill(std::process::Child);
    impl Drop for Kill {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let bystander = Kill(bystander);
    for lease in [
        tole_core::ledger::Lease {
            pid: 0,
            start_time: 0,
        },
        tole_core::ledger::Lease {
            pid: 1,
            start_time: 7,
        },
        // A live process, but recorded without its start time.
        tole_core::ledger::Lease {
            pid: bystander.0.id(),
            start_time: 0,
        },
    ] {
        tole_cli::spawned::record(lease);
    }
    tole_cli::spawned::terminate_all();
    // This process and the bystander were not signalled.
    assert!(tole_cli::ledger_file::lease_alive(
        &tole_cli::ledger_file::lease_of(std::process::id())
    ));
    assert!(tole_cli::ledger_file::lease_alive(
        &tole_cli::ledger_file::lease_of(bystander.0.id())
    ));
}

/// Ignores SIGTERM (`sleep` inherits that), and says so once the trap is set.
const IGNORES_TERM: &str = "trap '' TERM\n: > \"$PWD/ready-$$\"\nsleep 30";

/// Starts an [`IGNORES_TERM`] child and waits for its marker (#1396). The
/// spawn returns at the exec, before the shell has read its first line: a
/// SIGTERM sent then ends a child that ignores nothing yet, which a slow start
/// (macOS checks a new executable the first time it runs) makes the usual case.
fn start_ignoring_term(root: &Path, data: &Path, dir: &Path) -> tole_core::ledger::Lease {
    let t = tool(root, data, fake_tole(dir, IGNORES_TERM));
    let pid = start(&t, "consult")["pid"].as_u64().unwrap() as u32;
    let ready = root.join(format!("ready-{pid}"));
    common::wait_for(common::WAIT, "the child to ignore SIGTERM", || {
        ready.exists().then_some(())
    });
    tole_cli::ledger_file::lease_of(pid)
}

#[test]
fn a_child_that_ignores_sigterm_is_killed_and_a_zombie_group_is_forgotten() {
    let (_reap, _serial) = serial();
    let dir = TestDir::new("tole-deleg-children-term");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let lease = start_ignoring_term(&root, &data, &dir);
    assert_eq!(tole_cli::spawned::terminate_all(), 1);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(
        tole_cli::ledger_file::lease_alive(&lease),
        "it ignored SIGTERM"
    );
    assert_eq!(
        tole_cli::spawned::pending(),
        1,
        "the drain would wait for it"
    );
    // The drain's last step, after its grace: SIGKILL.
    tole_cli::spawned::kill_all();
    common::wait_for(common::WAIT, "the child to be killed", || {
        (!tole_cli::ledger_file::lease_alive(&lease)).then_some(())
    });
    assert_eq!(tole_cli::spawned::pending(), 0);

    // The timed escalation of one SIGTERM pass followed by passes until KILL_AFTER.
    let lease = start_ignoring_term(&root, &data, &dir);
    common::wait_for(Duration::from_secs(20), "the escalation to SIGKILL", || {
        tole_cli::spawned::terminate_all();
        (!tole_cli::ledger_file::lease_alive(&lease)).then_some(())
    });

    // A leader that exited leaves a zombie: its group has nothing live, so it is
    // not pending and is not counted as signalled.
    let t = tool(&root, &data, fake_tole(&dir, "exit 0"));
    let leader =
        tole_cli::ledger_file::lease_of(start(&t, "consult")["pid"].as_u64().unwrap() as u32);
    common::wait_for(common::WAIT, "the leader to exit", || {
        tole_cli::ledger_file::leader_gone(&leader).then_some(())
    });
    assert_eq!(tole_cli::spawned::pending(), 0);
    assert_eq!(tole_cli::spawned::terminate_all(), 0);
}

/// #1481, the no-effort half: this test process never installs a default
/// effort, so the parent's effective effort is unset and the child's argv
/// carries no `--effort` flag — a delegated spawn behaves like a direct
/// `tole mission` (the child resolves its own effort from env and config).
#[test]
fn a_child_of_a_parent_without_an_effort_is_launched_without_the_flag() {
    let _serial = serial();
    let dir = TestDir::new("tole-deleg-children-noeffort");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let bin = fake_tole(&dir, "printf '%s\\n' \"$@\" > \"$PWD/argv-$$\"\nexit 0");
    let t = tool(&root.canonicalize().unwrap(), &data, bin);
    let out = start(&t, "consult");
    let pid = out["pid"].as_u64().unwrap();
    let file = root.join(format!("argv-{pid}"));
    let argv = common::wait_for(common::WAIT, "the child's argv", || {
        std::fs::read_to_string(&file)
            .ok()
            .filter(|s| !s.is_empty())
    });
    assert!(!argv.lines().any(|l| l == "--effort"), "{argv}");
}

/// #1481: an explicit `effort` on the spawn call reaches the child's argv
/// as `--effort` (case and space forgiven, like the CLI flag is).
#[test]
fn an_explicit_effort_reaches_the_child_as_a_flag() {
    let _serial = serial();
    let dir = TestDir::new("tole-deleg-children-effort");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let bin = fake_tole(&dir, "printf '%s\\n' \"$@\" > \"$PWD/argv-$$\"\nexit 0");
    let t = tool(&root.canonicalize().unwrap(), &data, bin);
    let out = t
        .execute(json!({"task": "look around", "mode": "consult", "effort": " HIGH "}))
        .unwrap();
    let pid = out["pid"].as_u64().unwrap();
    let file = root.join(format!("argv-{pid}"));
    let argv = common::wait_for(common::WAIT, "the child's argv", || {
        std::fs::read_to_string(&file)
            .ok()
            .filter(|s| !s.is_empty())
    });
    let (levels, rest): (Vec<_>, Vec<_>) = argv
        .lines()
        .partition(|l| ["minimal", "low", "medium", "high"].contains(l));
    assert_eq!(levels, ["high"], "{argv}");
    assert_eq!(rest.iter().filter(|l| **l == "--effort").count(), 1);
}

/// #1481: an unknown effort is refused before anything is spawned.
#[test]
fn an_unknown_effort_is_refused_without_spawning() {
    let _serial = serial();
    let dir = TestDir::new("tole-deleg-children-effort-bad");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let t = tool(
        &root.canonicalize().unwrap(),
        &data,
        fake_tole(&dir, "exit 0"),
    );
    let e = t
        .execute(json!({"task": "look", "mode": "consult", "effort": "ultra"}))
        .unwrap_err();
    assert!(e.contains("effort"), "{e}");
    assert_eq!(tole_cli::spawned::terminate_all(), 0, "nothing spawned");
}
