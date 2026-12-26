//! #1599: an approved server that `tole serve --profile` leaves out is not
//! reported as removed, and `tole --profile .. plugin` still manages it.

#![cfg(all(feature = "shell-tools", feature = "mcp"))]

mod common;
mod serve_harness;
use serve_harness::{home_of, spawn_mock, workspace_dir, Serve};
use tole_core::plugin_lock::{LockEntry, Lockfile};

#[test]
fn a_server_the_profile_leaves_out_is_neither_removed_nor_unmanaged() {
    let dir = workspace_dir();
    let home = home_of(&dir);
    let data = home.join("tole");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        data.join("config.toml"),
        "mcp_server = [\"notes=/bin/false\"]\n[profiles.bare]\nmcp_servers = []\n",
    )
    .unwrap();
    let lock = data.join("plugins.lock");
    let mut approved = Lockfile::default();
    let entry = LockEntry {
        source: "stdio:/bin/false".into(),
        manifest_hash: "sha256:00".into(),
        ..LockEntry::default()
    };
    approved.servers.insert("notes".into(), entry);
    approved.save(&lock).unwrap();

    let out = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &home, &[])
        .args(["--profile", "bare", "plugin", "list", "--json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let listed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let state = listed["servers"][0]["state"].as_str().unwrap();
    assert!(!state.contains("not configured"), "{listed}");

    let env = [("TOLE_NO_UPDATE_CHECK", "1")];
    let args = ["--profile", "bare"];
    let serve = Serve::spawn_in_env_args(&spawn_mock(0), dir, true, &env, &args);
    let (code, v) = serve.http("GET", "/tools", None);
    assert_eq!(code, 200, "{v}");
    let row = &v["servers"][0];
    assert_eq!(row["name"], "notes", "{v}");
    assert_eq!(row["trust"], "left_out", "{v}");
    assert_eq!(row["state"], "approved (left out by the profile)", "{v}");
}
