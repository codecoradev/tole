//! #1394 end-to-end with the REAL binary: a pack writes its skills as TEXT and
//! never approves them, so a job that names one is `blocked`
//! (`skill_not_approved`) until the owner runs `tole skills approve`; and a
//! profile a pack writes has no `allow`, so an unattended run cannot write.
//!
//! The provider is a local mock that records request bodies and, for a prompt
//! with WRITE, asks for one `write_file` first.
#![cfg(all(unix, feature = "shell-tools"))]

mod common;
mod pack_common;
use pack_common::{with, Env, PACK};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Seen = Arc<Mutex<Vec<Value>>>;

fn completion(message: Value) -> Value {
    json!({"id": "c", "object": "chat.completion", "created": 1, "model": "mock",
        "choices": [{"index": 0, "message": message,
            "finish_reason": if message["tool_calls"].is_array() { "tool_calls" } else { "stop" }}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}})
}

fn reply(body: &Value) -> Value {
    let msgs = body["messages"].as_array().cloned().unwrap_or_default();
    let wants_write = msgs
        .iter()
        .any(|m| m["role"] == "user" && m["content"].as_str().unwrap_or("").contains("WRITE"));
    if wants_write && msgs.last().is_some_and(|m| m["role"] != "tool") {
        return completion(
            json!({"role": "assistant", "content": null, "tool_calls": [{"id": "call_1",
            "type": "function", "function": {"name": "write_file",
            "arguments": json!({"path": "out.txt", "content": "x"}).to_string()}}]}),
        );
    }
    completion(json!({"role": "assistant", "content": "done"}))
}

fn spawn_mock() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Seen = Arc::default();
    let seen2 = Arc::clone(&seen);
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let (mut buf, mut chunk, mut body) = (Vec::new(), [0u8; 16384], Value::Null);
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                let n = s.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    if let Ok(v) = serde_json::from_slice::<Value>(&buf[h + 4..]) {
                        body = v;
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let data = reply(&body).to_string();
            seen2.lock().unwrap().push(body);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                data.len()
            );
            let _ = s.write_all(head.as_bytes());
        }
    });
    (format!("http://{addr}/v1"), seen)
}

/// `tole cron run ID` against the mock provider.
fn run_job(e: &Env, url: &str, id: &str) -> String {
    let extra = [
        ("TOLE_STREAM", "0"),
        ("TOLE_BASE_URL", url),
        ("TOLE_MODEL", "env-model"),
        ("TOLE_API_KEY", "k"),
    ];
    let o = e.tole(&["cron", "run", id], &extra);
    assert!(o.status.success(), "{}", pack_common::text(&o));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn hash_of(apply_output: &str) -> String {
    apply_output
        .split_whitespace()
        .find(|w| w.starts_with("sha256:"))
        .expect("a hash in the apply output")
        .trim_end_matches(')')
        .to_string()
}

#[test]
fn a_job_naming_an_unapproved_pack_skill_is_blocked_until_the_owner_approves_it() {
    let (url, seen) = spawn_mock();
    let e = Env::new();
    let out = e.apply(&e.pack_file("p.toml", PACK));
    let hash = hash_of(&out);

    // Pinned by NAME with the hash of the text the pack wrote; the profile
    // lists no skill file, which would skip the approval gate.
    let job = e.job("pk-demo-one");
    assert_eq!(job["skills"], json!(["demo-skill"]));
    assert_eq!(job["skill_hashes"], json!([hash]));
    assert!(!e.config_text().contains("skills"));

    e.ok(&["cron", "resume", "pk-demo-one"]);
    let ran = run_job(&e, &url, "pk-demo-one");
    assert!(ran.contains("blocked 1"), "{ran}");
    assert!(seen.lock().unwrap().is_empty(), "no token may be spent");
    let ledger = std::fs::read_to_string(e.data().join("cron/jobs.jsonl")).unwrap();
    let blocked = ledger
        .lines()
        .find(|l| l.contains("skill_not_approved"))
        .unwrap();
    assert!(
        blocked.contains(&format!("tole skills approve demo-skill --hash {hash}")),
        "{blocked}"
    );

    // The owner approves exactly what the pack wrote; the next run goes.
    e.ok(&["skills", "approve", "demo-skill", "--hash", &hash]);
    std::thread::sleep(Duration::from_millis(1100));
    let ran = run_job(&e, &url, "pk-demo-one");
    assert!(ran.contains(" ok"), "{ran}");
    let body = seen.lock().unwrap().last().unwrap().to_string();
    assert!(
        body.contains("Do the demo."),
        "the skill text is in the run: {body}"
    );
    assert!(
        body.contains("You are the demo persona."),
        "the persona is in the run: {body}"
    );
}

#[test]
fn a_run_of_a_pack_profile_cannot_write_because_the_profile_has_no_allow() {
    let (url, seen) = spawn_mock();
    let e = Env::new();
    e.apply(&e.pack_file("p.toml", &with("Say goodbye.", "WRITE a file.")));
    e.ok(&["cron", "resume", "pk-demo-two"]);
    let ran = run_job(&e, &url, "pk-demo-two");
    assert!(!ran.contains("blocked 1"), "{ran}");
    assert!(!seen.lock().unwrap().is_empty(), "the model was asked");
    assert!(
        !e.work.join("out.txt").exists(),
        "a write ran unattended: {ran}"
    );
}
