//! #1355: a prompt carries its `request_id` on the wire when the caller gives
//! one, and a call without one sends the body it always did (an older server,
//! and every old caller, see no new key). A scripted one-shot server shows
//! the bytes; the behaviour of the real serve is in
//! `crates/tole-cli/tests/serve_request_id.rs`.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;
use tole_client::{Client, Error, PromptReply, PromptRequest};

/// One connection, answered with `status` and `body`; the request line and the
/// JSON body the client sent come back on the channel.
fn server(status: &str, body: Value) -> (String, mpsc::Receiver<(String, Value)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    let status = status.to_string();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let (head, sent) = loop {
            let n = s.read(&mut chunk).unwrap();
            assert!(n > 0, "the request ended early");
            buf.extend_from_slice(&chunk[..n]);
            let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&buf[..i]).into_owned();
            let want = head
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse().unwrap())
                })
                .unwrap_or(0usize);
            if buf.len() >= i + 4 + want {
                break (
                    head,
                    serde_json::from_slice(&buf[i + 4..i + 4 + want]).unwrap(),
                );
            }
        };
        let _ = tx.send((head.lines().next().unwrap().to_string(), sent));
        let body = body.to_string();
        let _ = s.write_all(
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        );
    });
    (url, rx)
}

fn client(url: &str) -> Client {
    Client::connect_tcp(url, Some("tok".into()), false).unwrap()
}

#[test]
fn the_request_id_is_sent_when_given() {
    let (url, rx) = server("200 OK", json!({"stopReason": "end_turn", "text": "ok"}));
    let req = PromptRequest::text("hello").with_request_id("req-1");
    assert_eq!(req.request_id.as_deref(), Some("req-1"));
    client(&url).prompt("s-1", &req).unwrap();
    let (line, sent) = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(line, "POST /sessions/s-1/prompt HTTP/1.1");
    assert_eq!(sent, json!({"text": "hello", "request_id": "req-1"}));
}

#[test]
fn a_prompt_without_an_id_sends_the_body_it_always_did() {
    let (url, rx) = server("200 OK", json!({"stopReason": "end_turn"}));
    client(&url)
        .prompt("s-1", &PromptRequest::text("hello"))
        .unwrap();
    let (_, sent) = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(
        sent,
        json!({"text": "hello"}),
        "no `request_id` key, no `images` key"
    );
}

#[test]
fn the_id_goes_with_images_and_the_conflict_is_a_typed_status() {
    let refusal = json!({"error": "a turn for this request_id is still running",
        "reason": "running", "entry": "e_4"});
    let (url, rx) = server("409 Conflict", refusal);
    let req = PromptRequest {
        images: vec!["0123456789abcdef".into()],
        ..PromptRequest::text("look").with_request_id("req-2")
    };
    let err = client(&url).prompt("s-1", &req).unwrap_err();
    assert!(matches!(err, Error::Status { status: 409, .. }), "{err:?}");
    let (_, sent) = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(
        sent,
        json!({"text": "look", "images": ["0123456789abcdef"], "request_id": "req-2"})
    );
}

#[test]
fn a_repeated_answer_says_so_and_decodes_back_to_what_the_server_sent() {
    let wire = json!({"stopReason": "end_turn", "duplicate": true, "entry": "e_3", "text": "first answer"});
    let reply: PromptReply = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        (reply.duplicate, reply.entry.as_deref()),
        (Some(true), Some("e_3"))
    );
    assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
    // An answer of a server that has no request ids has neither key.
    let old: PromptReply = serde_json::from_value(json!({"stopReason": "end_turn"})).unwrap();
    assert_eq!((old.duplicate, old.entry), (None, None));
}
