//! #994, review round 1: what a delegated child is launched as and what happens
//! to it when its server shuts down, with a fake `tole` that records its
//! arguments or just sleeps.
//!
//! - a `consult` child runs in plan mode (`consult never writes` is enforced by
//!   the missing Write tools, not by the model's good will); an `execute` child
//!   does not;
//! - `spawned::terminate_all` (what `tole serve` calls while it drains) ends the
//!   children this process started, and only those that are still the same
//!   process.

#![cfg(all(feature = "shell-tools", unix))]

use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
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

#[test]
fn a_consult_child_runs_in_plan_mode_and_an_execute_child_does_not() {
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
fn a_server_that_shuts_down_ends_the_children_it_started() {
    let dir = TestDir::new("tole-deleg-children-kill");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let t = tool(
        &root.canonicalize().unwrap(),
        &data,
        fake_tole(&dir, "exec sleep 120"),
    );
    let pid = start(&t, "consult")["pid"].as_u64().unwrap() as u32;
    let lease = tole_cli::ledger_file::lease_of(pid);
    assert!(tole_cli::ledger_file::lease_alive(&lease), "the child runs");
    // (The other test's children are short-lived and may still be counted.)
    assert!(tole_cli::spawned::terminate_all() >= 1);
    common::wait_for(common::WAIT, "the child to end", || {
        (!tole_cli::ledger_file::lease_alive(&lease)).then_some(())
    });
    // Safe to repeat once they are gone.
    tole_cli::spawned::terminate_all();
}
