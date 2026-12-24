use super::*;
use serde_json::json;

fn hook(cmd: &str) -> ProcessHook {
    let mut h = ProcessHook::new(cmd);
    h.timeout = Duration::from_secs(10);
    h
}

/// Write a shell script and hook it — whitespace splitting means
/// complex hooks are SCRIPT FILES, which is the documented v0
/// contract ("wrap complex commands in a script").
fn script_hook(body: &str) -> (ProcessHook, crate::test_dir::TestDir) {
    let dir = crate::test_dir::TestDir::new("tole-hook");
    let path = dir.join("hook.sh");
    std::fs::write(&path, body).unwrap();
    (hook(&format!("/bin/sh {}", path.display())), dir)
}

#[test]
fn exit_zero_is_a_noop() {
    let (h, dir) = script_hook("exit 0\n");
    assert_eq!(
        h.run("pretool", "write_file", &json!({}), None).unwrap(),
        None
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn exit_two_denies_with_stdout_reason() {
    let (h, dir) = script_hook("echo no-writes-today\nexit 2\n");
    let r = h
        .run("pretool", "write_file", &json!({"path": "x"}), None)
        .unwrap();
    assert_eq!(r.unwrap(), "denied by pretool hook: no-writes-today");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn exit_two_without_stdout_gets_a_default_reason() {
    let (h, dir) = script_hook("exit 2\n");
    let r = h.run("pretool", "run_command", &json!({}), None).unwrap();
    assert_eq!(r.unwrap(), "denied by pretool hook");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn other_nonzero_exit_is_a_hook_failure_not_a_deny() {
    let (h, dir) = script_hook("exit 3\n");
    assert!(h.run("pretool", "write_file", &json!({}), None).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stdin_payload_reaches_the_hook() {
    let capture_dir = crate::test_dir::TestDir::new("tole-hook-payload");
    let capture = capture_dir.join("payload.json");
    let body = format!("cat > {}\necho -n ok\n", capture.display());
    let (h, dir) = script_hook(&body);
    assert_eq!(
        h.run("posttool", "write_file", &json!({"path": "x"}), Some(true))
            .unwrap(),
        None
    );
    let payload: Value = serde_json::from_str(&std::fs::read_to_string(&capture).unwrap())
        .expect("hook received valid JSON on stdin");
    assert_eq!(payload["event"], "posttool");
    assert_eq!(payload["tool"], "write_file");
    assert_eq!(payload["input"]["path"], "x");
    assert_eq!(payload["ok"], true);
    drop(dir);
}

#[test]
fn a_sandboxed_gate_that_does_not_finish_is_a_deny() {
    let timeout = Duration::from_secs(30);
    let timed_out = "subprocess timed out after 30s and was killed".to_string();
    let (code, why) = sandboxed_failure(timed_out.clone(), true, timeout).unwrap();
    assert_eq!(code, SANDBOX_REFUSED);
    assert_eq!(
        why,
        "turnend: the stop gate timed out after 30s inside the sandbox and was killed; \
         a timeout is not a pass"
    );
    let (code, why) = sandboxed_failure("wait failed: boom".into(), true, timeout).unwrap();
    assert_eq!(code, SANDBOX_REFUSED);
    assert!(
        why.contains("did not finish") && why.contains("not a pass"),
        "{why}"
    );
    let spawn = format!("{} (is it on PATH?): x", crate::subprocess::SPAWN_FAILED);
    let (code, why) = sandboxed_failure(spawn, true, timeout).unwrap();
    assert_eq!(code, SANDBOX_REFUSED);
    assert!(why.contains("the sandbox did not start"), "{why}");
    // Unsandboxed: the #110 contract, the error as it was.
    for e in [timed_out, "wait failed: boom".to_string()] {
        assert_eq!(sandboxed_failure(e.clone(), false, timeout), Err(e));
    }
}

/// With the consumer off (the default) a gate that times out is still a
/// hook failure the caller logs and does not block on (#110).
#[test]
fn an_unsandboxed_gate_timeout_stays_a_non_blocking_failure() {
    let (h, dir) = script_hook("sleep 5\n");
    let h = h.with_timeout(Duration::from_millis(300));
    let e = h.run_raw(&json!({})).unwrap_err();
    assert!(e.contains("timed out"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn timeout_is_a_hook_failure() {
    let (mut h, dir) = script_hook("sleep 5\n");
    h.timeout = Duration::from_millis(300);
    assert!(h.run("pretool", "write_file", &json!({}), None).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
