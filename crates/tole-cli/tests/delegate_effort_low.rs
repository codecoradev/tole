//! #1481, the inheritance half: a parent whose effective effort is `low`
//! (installed like the startup gate installs it) passes it down to every
//! delegate child, and an explicit `effort` on the spawn call wins over it.
//!
//! One binary per installed value: the install is process-wide
//! (`OnceLock`, first call wins). The fake `tole` records its argv and
//! exits, so no child outlives its test.

#![cfg(all(feature = "shell-tools", unix))]

use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tole_cli::config_apply::install_effort;
use tole_cli::delegate::{DelegateTool, Delegator, Setup};
use tole_core::tool::Tool;

mod common;
use common::{wait_for, TestDir, WAIT};

fn fake_tole(dir: &Path) -> PathBuf {
    let bin = dir.join("fake-tole");
    std::fs::write(
        &bin,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$PWD/argv-$$\"\nexit 0\n",
    )
    .unwrap();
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

fn argv_of(t: &DelegateTool, root: &Path, input: serde_json::Value) -> String {
    let out: Value = t.execute(input).unwrap();
    let pid = out["pid"].as_u64().unwrap();
    let file = root.join(format!("argv-{pid}"));
    wait_for(WAIT, "the child's argv", || {
        std::fs::read_to_string(&file)
            .ok()
            .filter(|s| !s.is_empty())
    })
}

#[test]
fn a_child_inherits_the_parent_s_effective_effort() {
    install_effort(Some("low".into()));
    let dir = TestDir::new("tole-deleg-effort-low");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let t = tool(&root, &data, fake_tole(&dir));
    let argv = argv_of(&t, &root, json!({"task": "look around", "mode": "consult"}));
    assert!(argv.lines().any(|l| l == "low"), "{argv}");
}

#[test]
fn an_explicit_effort_on_the_spawn_call_wins_over_the_inherited_one() {
    install_effort(Some("low".into()));
    let dir = TestDir::new("tole-deleg-effort-low-explicit");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let t = tool(&root, &data, fake_tole(&dir));
    let argv = argv_of(
        &t,
        &root,
        json!({"task": "look around", "mode": "consult", "effort": "high"}),
    );
    assert!(argv.lines().any(|l| l == "high"), "{argv}");
    assert!(!argv.lines().any(|l| l == "low"), "{argv}");
}
