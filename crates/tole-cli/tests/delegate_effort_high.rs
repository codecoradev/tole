//! #1481, the inheritance half from a high parent: a parent whose
//! effective effort is `high` (installed like the startup gate installs
//! it) passes it down to its delegate children.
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

#[test]
fn a_child_inherits_the_parent_s_high_effort() {
    install_effort(Some("high".into()));
    let dir = TestDir::new("tole-deleg-effort-high");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let t = tool(&root, &data, fake_tole(&dir));
    let out: Value = t
        .execute(json!({"task": "look around", "mode": "consult"}))
        .unwrap();
    let pid = out["pid"].as_u64().unwrap();
    let file = root.join(format!("argv-{pid}"));
    let argv = wait_for(WAIT, "the child's argv", || {
        std::fs::read_to_string(&file)
            .ok()
            .filter(|s| !s.is_empty())
    });
    assert!(argv.lines().any(|l| l == "high"), "{argv}");
}
