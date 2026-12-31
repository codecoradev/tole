//! Approval auto mode (#995) on the real `tole serve`: what a user config and a project
//! config can and cannot do. No class is released, so nothing is ever judged here; the
//! decision itself is tested in-process (`src/serve/auto.rs`).

#![cfg(feature = "shell-tools")]

mod common;
use common::TestDir;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Stdio};

const TABLE: &str = "[approvals.auto]\nenabled = true\npaths = [\"docs/**/*.md\"]\n\
                     [profiles.on.approvals_auto]\nenabled = true\n";

struct Kill(Child);

impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `tole serve` with a user config and a project config (empty = none).
fn serve(base: &TestDir, user: &str, project: &str) -> (Kill, u16) {
    std::fs::create_dir_all(base.join("home/tole")).unwrap();
    std::fs::create_dir_all(base.join("w/.tole")).unwrap();
    std::fs::write(base.join("home/tole/config.toml"), user).unwrap();
    if !project.is_empty() {
        std::fs::write(base.join("w/.tole/config.toml"), project).unwrap();
        // Trusted by the owner, and still not enough.
        let exe = env!("CARGO_BIN_EXE_tole");
        let out = common::hermetic_command(exe, &base.join("home"), &[])
            .args(["config", "trust", "--yes"])
            .current_dir(base.join("w"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }
    let (child, port) = common::spawn_listening(|p| {
        let mut cmd = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &base.join("home"), &[]);
        cmd.args(["serve", "--port", &p.to_string(), "--token", "t0ken"])
            .current_dir(base.join("w"))
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        cmd
    });
    (Kill(child), port)
}

fn post(port: u16, path: &str, body: &Value) -> (u16, Value) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let body = body.to_string();
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer t0ken\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let code = out.split(' ').nth(1).unwrap().parse().unwrap();
    let json = out.split_once("\r\n\r\n").unwrap().1;
    (code, serde_json::from_str(json).unwrap())
}

#[test]
fn the_user_config_turns_it_on_and_the_switch_turns_it_off() {
    let base = TestDir::new("tole-serve-approval-auto-on");
    let (_serve, port) = serve(&base, TABLE, "");
    let on = json!({"profile": "on", "approval_auto": true});
    assert_eq!(post(port, "/sessions", &on).0, 400);
    let off = json!({"profile": "on", "approval_auto": false});
    assert_eq!(post(port, "/sessions", &off).0, 200);
    assert_eq!(
        post(port, "/approvals/auto", &json!({"enabled": true})).0,
        400
    );
    let (code, v) = post(port, "/approvals/auto", &json!({"enabled": false}));
    assert_eq!((code, v), (200, json!({"enabled": false})));
}

#[test]
fn a_project_config_does_not_turn_it_on() {
    let base = TestDir::new("tole-serve-approval-auto-project");
    let (_serve, port) = serve(&base, "", TABLE);
    let (code, v) = post(port, "/approvals/auto", &json!({"enabled": false}));
    assert_eq!((code, v), (404, json!({"error": "not found"})));
}

/// A trusted project config that names the provider would choose who answers the judge's
/// call: auto mode does not start, and `config check` and `doctor` say why.
#[test]
fn a_projects_provider_keeps_it_off() {
    let base = TestDir::new("tole-serve-approval-auto-provider");
    let project = "base_url = \"http://127.0.0.1:9/v1\"\nmodel = \"m\"\n";
    let (_serve, port) = serve(&base, TABLE, project);
    let off = json!({"enabled": false});
    assert_eq!(post(port, "/approvals/auto", &off).0, 404);
    for args in [["config", "check"].as_slice(), &["doctor"]] {
        let exe = env!("CARGO_BIN_EXE_tole");
        let out = common::hermetic_command(exe, &base.join("home"), &[])
            .args(args)
            .current_dir(base.join("w"))
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(out.contains("without effect"), "{args:?}: {out}");
        assert!(
            out.contains("off, because base_url comes from"),
            "{args:?}: {out}"
        );
    }
}

/// Serve cannot be started past the owner's config (#855), so there is no serve that
/// ignores the profiles and still takes the `[approvals.auto]` table.
#[test]
fn serve_refuses_no_config() {
    let base = TestDir::new("tole-serve-approval-auto-no-config");
    std::fs::create_dir_all(base.join("home/tole")).unwrap();
    std::fs::write(base.join("home/tole/config.toml"), TABLE).unwrap();
    let exe = env!("CARGO_BIN_EXE_tole");
    let out = common::hermetic_command(exe, &base.join("home"), &[])
        .args(["serve", "--port", "0", "--token", "t0ken", "--no-config"])
        .current_dir(base.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("--no-config is refused for `tole serve`"),
        "{err}"
    );
}

/// The clean end of a real serve seals the sessions that have auto mode, and no other log
/// gets a new word; a killed serve leaves no seal.
#[cfg(unix)]
#[test]
fn a_signalled_serve_seals_and_a_killed_one_does_not() {
    for (signal, sealed) in [("TERM", true), ("KILL", false)] {
        let base = TestDir::new("tole-serve-approval-auto-seal");
        let (mut serve, port) = serve(&base, TABLE, "");
        let logs = [json!({"profile": "on"}), json!({})].map(|body| {
            let (code, v) = post(port, "/sessions", &body);
            assert_eq!(code, 200, "{v}");
            let id = v["sessionId"].as_str().unwrap().to_string();
            base.join(format!("w/.tole/sessions/{id}.jsonl"))
        });
        let read = |p: &std::path::PathBuf| std::fs::read_to_string(p).unwrap();
        let before = logs.each_ref().map(read);
        let pid = serve.0.id().to_string();
        let sent = std::process::Command::new("kill")
            .args(["-s", signal, &pid])
            .status();
        assert!(sent.unwrap().success());
        assert_eq!(serve.0.wait().unwrap().success(), sealed);
        assert_eq!(read(&logs[0]).contains("approval_auto_sealed"), sealed);
        assert_eq!(read(&logs[1]), before[1], "without auto mode: nothing new");
    }
}

/// Turned on without effect: the start of serve says that no profile opted in. A table
/// that is off or absent adds no line.
#[cfg(unix)]
#[test]
fn the_start_says_that_no_profile_opted_in() {
    let table = |on| format!("[approvals.auto]\nenabled = {on}\n");
    for (user, told) in [
        (table(true), true),
        (table(false), false),
        (String::new(), false),
    ] {
        let base = TestDir::new("tole-serve-approval-auto-told");
        std::fs::create_dir_all(base.join("home/tole")).unwrap();
        std::fs::write(base.join("home/tole/config.toml"), &user).unwrap();
        let file = base.join("stderr");
        let mut cmd = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &base.join("home"), &[]);
        cmd.args(["serve", "--port", "0", "--token", "t0ken"])
            .current_dir(base.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(&file).unwrap());
        let mut serve = Kill(cmd.spawn().unwrap());
        let read = || std::fs::read_to_string(&file).unwrap();
        let start = std::time::Instant::now();
        while !read().contains("listening on") {
            assert!(start.elapsed().as_secs() < 60, "{}", read());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Its end: everything the start had to say is out.
        let pid = serve.0.id().to_string();
        let sent = std::process::Command::new("kill").arg(&pid).status();
        assert!(sent.unwrap().success());
        assert!(serve.0.wait().unwrap().success());
        let line = "tole serve: approval auto mode: off (enabled, but no profile sets";
        assert_eq!(read().contains(line), told, "{}", read());
        assert_eq!(read().contains("auto mode"), told, "{}", read());
    }
}
