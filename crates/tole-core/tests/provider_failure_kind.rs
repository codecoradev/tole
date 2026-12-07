//! The kind of a failed call of the REAL `OpenAiProvider` against a local mock
//! server: it comes from the HTTP status and the transport's error class, never
//! from the reply body, and it is gone again once a call succeeds.

use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;
use tole_core::cancel::CancelToken;
use tole_core::entry::{Entry, EntryType};
use tole_core::failover::{FailoverProvider, Link};
use tole_core::openai::{OpenAiConfig, OpenAiProvider};
use tole_core::provider::failure::FailureKind as K;
use tole_core::provider::Provider;

fn user(text: &str) -> Vec<Entry> {
    vec![Entry {
        id: "u1".into(),
        parent_id: None,
        seq: 1,
        kind: EntryType::new(EntryType::MESSAGE),
        payload: json!({"role": "user", "text": text}),
        timestamp: 0,
    }]
}

/// Answers the connections in order with `raws` (whole HTTP responses; the
/// last one repeats), after reading the request head. Returns the base url.
fn serve_in_turn(raws: Vec<String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for (n, conn) in listener.incoming().enumerate() {
            let Ok(mut s) = conn else { continue };
            let mut buf = [0u8; 16384];
            let _ = s.read(&mut buf);
            let _ = s.write_all(raws[n.min(raws.len() - 1)].as_bytes());
        }
    });
    format!("http://{addr}/v1")
}

fn serve(raw: String) -> String {
    serve_in_turn(vec![raw])
}

fn reply(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn provider(url: String, streaming: bool) -> OpenAiProvider {
    OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"))
        .with_streaming(streaming)
        .with_timeout(Duration::from_secs(5))
}

/// Words that would flip a reader of the text to another kind.
const HOSTILE: &str = r#"{"error":{"message":"401 Unauthorized: invalid api key. rate limit (429) exceeded, quota exhausted, \
    timeout, connection refused, 503 Service Unavailable","code":"rate_limit_exceeded"}}"#;

#[test]
fn the_status_decides_the_kind_and_the_body_cannot_change_it() {
    for streaming in [false, true] {
        for (status, want) in [
            ("400 Bad Request", K::BadRequest),
            ("401 Unauthorized", K::AuthRefused),
            ("402 Payment Required", K::LimitReached),
            ("403 Forbidden", K::AuthRefused),
            ("404 Not Found", K::BadRequest),
            ("408 Request Timeout", K::Timeout),
            ("418 I'm a teapot", K::BadRequest),
            ("422 Unprocessable Entity", K::BadRequest),
            ("429 Too Many Requests", K::LimitReached),
            ("500 Internal Server Error", K::ServerError),
            ("503 Service Unavailable", K::ServerError),
            ("529 Overloaded", K::ServerError),
        ] {
            // The same status with a quiet body and with the hostile one.
            for body in [r#"{"error":"x"}"#, HOSTILE, "", "<html>rate limit</html>"] {
                let mut p = provider(serve(reply(status, body)), streaming);
                let err = p.complete(&user("hi")).unwrap_err();
                assert_eq!(
                    p.last_failure_kind(),
                    Some(want),
                    "{status} / {body} / {err}"
                );
            }
        }
    }
}

#[test]
fn a_refused_connection_is_a_network_failure() {
    // Bind, note the port, close it: nothing listens there.
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut p = provider(format!("http://{addr}/v1"), false);
    p.complete(&user("hi")).unwrap_err();
    assert_eq!(p.last_failure_kind(), Some(K::Network));
}

#[test]
fn a_call_that_runs_out_of_time_is_a_timeout() {
    // Accepts the connection and never answers.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    let hold = std::thread::spawn(move || {
        let held = listener.accept();
        let _ = stop_rx.recv();
        drop(held);
    });
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"))
        .with_streaming(false)
        .with_timeout(Duration::from_millis(300));
    p.complete(&user("hi")).unwrap_err();
    assert_eq!(p.last_failure_kind(), Some(K::Timeout));
    let _ = stop_tx.send(());
    hold.join().unwrap();
}

#[test]
fn a_stream_that_is_cut_is_a_network_failure() {
    // 200 with a stream of 10 000 promised bytes, 40 sent, then the socket closes.
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 10000\r\nConnection: close\r\n\r\n";
    let cut = format!("{head}data: {{\"choices\":[{{\"delta\":{{}}}}]}}\n\n");
    let mut p = provider(serve(cut), true);
    p.complete(&user("hi")).unwrap_err();
    assert_eq!(p.last_failure_kind(), Some(K::Network));
}

#[test]
fn a_reply_that_is_not_understood_has_no_structured_cause() {
    // Status 200, body that is not a completion: prose is all there is.
    let mut p = provider(
        serve(reply("200 OK", r#"{"unexpected":"401 rate limit"}"#)),
        false,
    );
    p.complete(&user("hi")).unwrap_err();
    assert_eq!(p.last_failure_kind(), None);
}

#[test]
fn the_kind_describes_the_last_call_only() {
    let ok = r#"{"choices":[{"message":{"role":"assistant","content":"fine"}}]}"#;
    let url = serve_in_turn(vec![
        reply("503 Service Unavailable", ""),
        reply("200 OK", ok),
    ]);
    let mut p = provider(url, false);
    p.complete(&user("hi")).unwrap_err();
    assert_eq!(p.last_failure_kind(), Some(K::ServerError));
    // The same provider, the next call answers: the kind is gone.
    assert!(p.complete(&user("hi")).is_ok());
    assert_eq!(p.last_failure_kind(), None);
}

#[test]
fn a_cancel_aware_call_adopts_the_kind_and_forgets_an_older_one() {
    let mut p = provider(serve(reply("403 Forbidden", HOSTILE)), false);
    let c = CancelToken::default();
    p.complete_with_cancel(&user("hi"), &c).unwrap_err();
    assert_eq!(p.last_failure_kind(), Some(K::AuthRefused));
    // A call that never starts (already cancelled) must not report the old kind.
    c.cancel();
    p.complete_with_cancel(&user("hi"), &c).unwrap_err();
    assert_eq!(p.last_failure_kind(), None);
}

#[test]
fn a_boxed_provider_and_a_failover_chain_report_the_last_links_kind() {
    let link = |label: &str, status: &str| Link {
        label: label.into(),
        provider: Box::new(provider(serve(reply(status, HOSTILE)), false)),
    };
    // The primary is down (a failover error), the reserve refuses the key: the
    // step failed with the reserve's cause.
    let mut chain = FailoverProvider::new(vec![
        link("primary", "503 Service Unavailable"),
        link("reserve", "401 Unauthorized"),
    ]);
    chain.complete(&user("hi")).unwrap_err();
    assert_eq!(chain.last_failure_kind(), Some(K::AuthRefused));
    let boxed: Box<dyn Provider> = Box::new(chain);
    assert_eq!(boxed.last_failure_kind(), Some(K::AuthRefused));
    // One link: its own kind.
    let mut single = FailoverProvider::new(vec![link("only", "429 Too Many Requests")]);
    single.complete(&user("hi")).unwrap_err();
    assert_eq!(single.last_failure_kind(), Some(K::LimitReached));
}

/// A server that sends `head_and_part` (a chunked reply cut inside a chunk) and
/// then either closes the socket (`hold == false`) or keeps it open and silent
/// until the returned sender fires or drops (`hold == true`).
fn serve_part(head_and_part: String, hold: bool) -> (String, std::sync::mpsc::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let Ok((mut s, _)) = listener.accept() else {
            return;
        };
        let mut buf = [0u8; 16384];
        let _ = s.read(&mut buf);
        let _ = s.write_all(head_and_part.as_bytes());
        let _ = s.flush();
        if hold {
            // Bounded: gives up on its own even if the test never signals.
            let _ = stop_rx.recv_timeout(Duration::from_secs(10));
        }
    });
    (url, stop_tx)
}

const CHUNKED_HEAD: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n";

/// One whole chunk of a chunked body.
fn chunk(data: &str) -> String {
    format!("{:x}\r\n{data}\r\n", data.len())
}

/// A chunk that promises 0x80 bytes and carries 20: cut or stalled inside it.
fn short_chunk() -> String {
    "80\r\n{\"choices\":[{\"messa".to_string()
}

#[test]
fn a_chunked_reply_cut_in_the_body_is_a_network_failure() {
    // Promises a 0x80 byte chunk, sends 20 bytes, closes: no Content-Length, so
    // the body is read through the chunked decoder.
    let (url, _stop) = serve_part(format!("{CHUNKED_HEAD}{}", short_chunk()), false);
    let mut p = provider(url, false);
    p.complete(&user("hi")).unwrap_err();
    assert_eq!(p.last_failure_kind(), Some(K::Network));
}

#[test]
fn a_chunked_reply_that_stalls_in_the_body_is_a_timeout() {
    let (url, stop) = serve_part(format!("{CHUNKED_HEAD}{}", short_chunk()), true);
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"))
        .with_streaming(false)
        .with_timeout(Duration::from_millis(400));
    let started = std::time::Instant::now();
    p.complete(&user("hi")).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(8), "bounded");
    assert_eq!(p.last_failure_kind(), Some(K::Timeout));
    let _ = stop.send(());
}

#[test]
fn a_stream_that_stalls_after_its_first_event_is_a_timeout() {
    let head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
    let event = chunk("data: {\"choices\":[{\"delta\":{}}]}\n\n");
    let (url, stop) = serve_part(format!("{head}{event}"), true);
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"))
        .with_streaming(true)
        .with_timeout(Duration::from_millis(400));
    p.complete(&user("hi")).unwrap_err();
    assert_eq!(p.last_failure_kind(), Some(K::Timeout));
    let _ = stop.send(());
}

#[test]
fn a_chunked_reply_that_is_not_json_has_no_structured_cause() {
    // A whole, well-formed chunked body that is not JSON: a parse failure is
    // not a transport fact, whatever its prose says.
    let body = format!("{}0\r\n\r\n", chunk("401 rate limit timeout 503 x"));
    let (url, _stop) = serve_part(format!("{CHUNKED_HEAD}{body}"), false);
    let mut p = provider(url, false);
    p.complete(&user("hi")).unwrap_err();
    assert_eq!(p.last_failure_kind(), None);
}

#[test]
fn a_failover_chain_forgets_a_failure_once_a_later_call_answers() {
    let ok = r#"{"choices":[{"message":{"role":"assistant","content":"fine"}}]}"#;
    // One link that fails once and then answers.
    let url = serve_in_turn(vec![
        reply("429 Too Many Requests", ""),
        reply("200 OK", ok),
    ]);
    let mut chain = FailoverProvider::new(vec![Link {
        label: "only".into(),
        provider: Box::new(provider(url, false)),
    }]);
    chain.complete(&user("hi")).unwrap_err();
    assert_eq!(chain.last_failure_kind(), Some(K::LimitReached));
    assert!(chain.complete(&user("hi")).is_ok());
    assert_eq!(
        chain.last_failure_kind(),
        None,
        "no stale kind after success"
    );
    // And failing again reports the new cause, not the first one.
    let url = serve_in_turn(vec![
        reply("429 Too Many Requests", ""),
        reply("200 OK", ok),
        reply("503 Service Unavailable", ""),
    ]);
    let mut chain = FailoverProvider::new(vec![Link {
        label: "only".into(),
        provider: Box::new(provider(url, false)),
    }]);
    chain.complete(&user("hi")).unwrap_err();
    assert!(chain.complete(&user("hi")).is_ok());
    chain.complete(&user("hi")).unwrap_err();
    assert_eq!(chain.last_failure_kind(), Some(K::ServerError));
}

#[test]
fn a_primary_that_fails_while_the_reserve_answers_leaves_no_kind() {
    let ok = r#"{"choices":[{"message":{"role":"assistant","content":"fine"}}]}"#;
    let mut chain = FailoverProvider::new(vec![
        Link {
            label: "primary".into(),
            provider: Box::new(provider(serve(reply("503 Service Unavailable", "")), false)),
        },
        Link {
            label: "reserve".into(),
            provider: Box::new(provider(serve(reply("200 OK", ok)), false)),
        },
    ]);
    assert!(chain.complete(&user("hi")).is_ok(), "the reserve answers");
    assert_eq!(chain.last_failure_kind(), None);
}

#[test]
fn a_last_link_with_no_structured_cause_reports_none_not_the_primarys_kind() {
    // The primary is down (503); the reserve answers 200 with something that is
    // not a completion: the step failed with a cause nobody structured.
    let mut chain = FailoverProvider::new(vec![
        Link {
            label: "primary".into(),
            provider: Box::new(provider(serve(reply("503 Service Unavailable", "")), false)),
        },
        Link {
            label: "reserve".into(),
            provider: Box::new(provider(serve(reply("200 OK", r#"{"odd":1}"#)), false)),
        },
    ]);
    chain.complete(&user("hi")).unwrap_err();
    assert_eq!(chain.last_failure_kind(), None);
}
