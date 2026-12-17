//! ureq 3.6 is built `rustls-no-provider` (ring is the only crypto provider, no
//! aws-lc) and PANICS at the first TLS connection when no process-level
//! provider is installed. Building a tool installs `ring`, so the TLS client
//! config builds (the handshake then fails cleanly against a peer that hangs up).

use serde_json::json;
use std::net::TcpListener;
use tole_core::systemone::SystemOneTool;
use tole_core::tool::Tool;

#[test]
fn https_call_fails_cleanly_instead_of_panicking_without_a_provider() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || drop(listener.accept()));
    let tool = SystemOneTool::new(format!("https://127.0.0.1:{port}/decide"), "key");
    let input = json!({"state": {}, "questions": [
        {"id": "q", "type": "choice", "criteria": {"a": "first", "b": "second"}}
    ]});
    let err = tool
        .execute(input)
        .expect_err("a hung-up peer cannot answer");
    assert!(err.starts_with("systemone: "), "{err}");
    peer.join().unwrap();
}
