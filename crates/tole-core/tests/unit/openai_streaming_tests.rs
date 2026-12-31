use super::*;
use crate::entry::{Entry, EntryType};
use std::sync::{Arc, Mutex};

/// One-shot SSE mock: serves the given pre-built stream body and
/// captures the raw request for envelope assertions.
fn serve_stream(body: String, capture: Arc<Mutex<String>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            use std::io::Read;
            // Read until the full content-length body has arrived —
            // a single read can return headers only.
            let mut buf: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..h]).to_string();
                    let clen: usize = head
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.eq_ignore_ascii_case("content-length") {
                                v.trim().parse().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    if buf.len() >= h + 4 + clen {
                        break;
                    }
                }
            }
            *capture.lock().unwrap() = String::from_utf8_lossy(&buf).to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
        }
    });
    format!("http://{addr}/v1")
}

#[test]
fn streaming_builds_tool_call_from_fragments_and_captures_usage() {
    let capture = Arc::new(Mutex::new(String::new()));
    let url = serve_stream(
        concat!(
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"reasoning\":\"I will \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\"write the file\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"write_file\",\"arguments\":\"{\\\"pa\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"th\\\":\\\"a.txt\\\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":4,\"total_tokens\":13}}\n\n",
            "data: [DONE]\n\n",
        )
        .to_string(),
        Arc::clone(&capture),
    );
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"));
    let fired: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let t_sink = Arc::clone(&fired);
    let r_sink = Arc::clone(&fired);
    p = p.with_delta_sinks(
        Some(Arc::new(move |t: &str| {
            t_sink.lock().unwrap().push(format!("text:{t}"))
        })),
        Some(Arc::new(move |r: &str| {
            r_sink.lock().unwrap().push(format!("think:{r}"))
        })),
    );
    let out = p.complete(&[]).unwrap();
    // Envelope asserted on the wire: stream fields ride the request.
    {
        // Compact: send_json may serialize with spaces after colons.
        let req: String = capture
            .lock()
            .unwrap()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(req.contains("\"stream\":true"), "{}", req);
        assert!(req.contains("include_usage"), "{}", req);
    }
    match out {
        ProviderOutput::ToolCall { tool, input } => {
            assert_eq!(tool, "write_file");
            assert_eq!(input, json!({"path": "a.txt"}), "fragments concatenate");
        }
        other => panic!("expected tool call, got {other:?}"),
    }
    assert_eq!(
        *fired.lock().unwrap(),
        vec!["think:I will ", "think:write the file"],
        "sinks fire per burst, in stream order"
    );
    // Usage from the final chunk feeds the durable ledger.
    assert_eq!(p.last_usage().unwrap()["prompt_tokens"], json!(9));
    // The reasoning sink already delivered the thought: no replay.
    assert!(p.last_reasoning().is_none());
}

/// Reader that yields `data` then fails, like a dropped connection.
struct CutReader {
    data: std::io::Cursor<Vec<u8>>,
}
impl std::io::Read for CutReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = std::io::Read::read(&mut self.data, buf)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionReset,
                "connection reset by peer",
            ));
        }
        Ok(n)
    }
}

fn cut_stream(body: &str) -> std::io::BufReader<CutReader> {
    std::io::BufReader::new(CutReader {
        data: std::io::Cursor::new(body.as_bytes().to_vec()),
    })
}

#[test]
fn a_stream_cut_after_live_output_is_not_a_failover_error() {
    let seen = Arc::new(Mutex::new(String::new()));
    let sink_seen = Arc::clone(&seen);
    let sink: DeltaSink = Arc::new(move |t: &str| sink_seen.lock().unwrap().push_str(t));
    let mut p = OpenAiProvider::new(OpenAiConfig::new("http://unused", "m", "sk-test"))
        .with_delta_sinks(Some(sink), None);
    let e = p
        .complete_streaming(cut_stream(
            "data: {\"choices\":[{\"delta\":{\"content\":\"hel\"}}]}\n\n",
        ))
        .unwrap_err()
        .0;
    assert_eq!(*seen.lock().unwrap(), "hel");
    assert!(
        e.starts_with(crate::failover::STREAM_CUT_AFTER_OUTPUT),
        "{e}"
    );
    assert!(!crate::failover::is_failover_error(&e), "{e}");
}

#[test]
fn a_stream_cut_before_any_output_still_fails_over() {
    let seen = Arc::new(Mutex::new(String::new()));
    let sink_seen = Arc::clone(&seen);
    let sink: DeltaSink = Arc::new(move |t: &str| sink_seen.lock().unwrap().push_str(t));
    let mut p = OpenAiProvider::new(OpenAiConfig::new("http://unused", "m", "sk-test"))
        .with_delta_sinks(Some(sink), None);
    let e = p
        .complete_streaming(cut_stream(": keep-alive\n\n"))
        .unwrap_err()
        .0;
    assert!(e.starts_with("stream read: "), "{e}");
    assert!(crate::failover::is_failover_error(&e), "{e}");
}

#[test]
fn streaming_text_final_without_sinks_keeps_turn_end_reasoning() {
    let capture = Arc::new(Mutex::new(String::new()));
    let url = serve_stream(
        concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\"thinking\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"hel\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        )
        .to_string(),
        Arc::clone(&capture),
    );
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"));
    let out = p.complete(&[]).unwrap();
    match out {
        ProviderOutput::Final { text } => assert_eq!(text, "hello"),
        other => panic!("expected final, got {other:?}"),
    }
    // No sink: the accumulated thought surfaces once, turn-end.
    assert_eq!(p.last_reasoning().unwrap(), "thinking");
}

/// One-shot SSE mock that serves the given bodies on SEQUENTIAL
/// connections over ONE port — so a single provider instance can
/// make several complete() calls (issue #232 stale-state coverage
/// requires the SAME provider across responses).
fn serve_stream_seq(bodies: Vec<String>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for body in bodies {
            let Ok((mut s, _)) = listener.accept() else {
                break;
            };
            use std::io::Read;
            let mut buf = [0u8; 8192];
            let _ = s.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
        }
    });
    format!("http://{addr}/v1")
}

/// Keep-alive SSE mock for connection-reuse tests (issue #479).
/// Serves a chunked `[DONE]` stream per request on each connection.
/// `hold` = never send the chunked terminator (the body stays open
/// until `release`); otherwise the terminator follows at once.
struct KeepAliveMock {
    url: String,
    /// Accepted TCP connections. Every one is a chat connection:
    /// there is no side channel, the counters are read in process.
    conns: Arc<std::sync::atomic::AtomicUsize>,
    /// Connections the client closed while the mock still held them.
    closed: Arc<std::sync::atomic::AtomicUsize>,
    release: Arc<std::sync::atomic::AtomicBool>,
}

fn serve_keepalive(body: &'static str, hold: bool) -> KeepAliveMock {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let conns = Arc::new(AtomicUsize::new(0));
    let closed = Arc::new(AtomicUsize::new(0));
    let release = Arc::new(AtomicBool::new(false));
    let (c, cl, rel) = (conns.clone(), closed.clone(), release.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            c.fetch_add(1, SeqCst);
            let (cl, rel) = (cl.clone(), rel.clone());
            std::thread::spawn(move || {
                s.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
                let mut buf: Vec<u8> = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    // One full request (headers + content-length body).
                    loop {
                        if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buf[..h]).to_string();
                            let clen: usize = head
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    k.eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse().ok())?
                                })
                                .unwrap_or(0);
                            if buf.len() >= h + 4 + clen {
                                buf.drain(..h + 4 + clen);
                                break;
                            }
                        }
                        match s.read(&mut chunk) {
                            Ok(0) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                            Err(e)
                                if e.kind() == std::io::ErrorKind::WouldBlock
                                    || e.kind() == std::io::ErrorKind::TimedOut =>
                            {
                                if rel.load(SeqCst) {
                                    return;
                                }
                            }
                            Err(_) => return,
                        }
                    }
                    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
                    let mut resp = format!("{head}{:x}\r\n{body}\r\n", body.len());
                    if !hold {
                        resp.push_str("0\r\n\r\n");
                    }
                    if s.write_all(resp.as_bytes()).is_err() {
                        return;
                    }
                    if hold {
                        // Body never ends: wait for the client to close.
                        loop {
                            match s.read(&mut chunk) {
                                Ok(0) => {
                                    cl.fetch_add(1, SeqCst);
                                    return;
                                }
                                Ok(_) => {}
                                Err(_) if rel.load(SeqCst) => return,
                                Err(_) => {}
                            }
                        }
                    }
                }
            });
        }
    });
    KeepAliveMock {
        url,
        conns,
        closed,
        release,
    }
}

const DONE_BODY: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
    "data: [DONE]\n\n",
);
/// Valid stream that ends in `Err` (empty answer) with the body open.
const EMPTY_BODY: &str = "data: [DONE]\n\n";

fn count(a: &Arc<std::sync::atomic::AtomicUsize>) -> usize {
    a.load(std::sync::atomic::Ordering::SeqCst)
}

/// Poll until `cond` holds (up to the shared 60 s bound: only a failing
/// run waits for it, a starved machine must not fail a true condition).
fn wait_for(cond: impl Fn() -> bool) -> bool {
    crate::test_dir::poll_until(crate::test_dir::WAIT, || cond().then_some(())).is_some()
}

#[test]
fn streamed_requests_reuse_one_connection() {
    let mock = serve_keepalive(DONE_BODY, false);
    let mut p = OpenAiProvider::new(OpenAiConfig::new(mock.url.clone(), "m", "sk-test"));
    for _ in 0..9 {
        let out = p.complete(&[]).unwrap();
        assert!(matches!(out, ProviderOutput::Final { ref text } if text == "hi"));
        // The drain reads the terminator off-thread: wait until it has
        // finished, so the next request finds the connection back in
        // the pool (not after a guessed beat).
        assert!(
            wait_for(|| count(&p.drain_live) == 0),
            "the drain never finished"
        );
    }
    assert_eq!(count(&mock.conns), 1, "9 streamed requests, 1 connection");
}

#[test]
fn a_held_open_body_does_not_delay_the_turn() {
    let mock = serve_keepalive(DONE_BODY, true);
    let mut p = OpenAiProvider::new(OpenAiConfig::new(mock.url.clone(), "m", "sk-test"));
    let t = std::time::Instant::now();
    p.complete(&[]).unwrap();
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    mock.release
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

#[test]
fn drain_threads_are_bounded_and_the_overflow_closes() {
    let mock = serve_keepalive(DONE_BODY, true);
    let mut p = OpenAiProvider::new(OpenAiConfig::new(mock.url.clone(), "m", "sk-test"));
    for _ in 0..3 {
        p.complete(&[]).unwrap();
    }
    assert_eq!(count(&mock.conns), 3);
    // The 3rd request is over the cap: its connection closes at once.
    assert!(wait_for(|| count(&mock.closed) >= 1), "overflow not closed");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(count(&mock.closed), 1, "2 drains stay parked, 1 closed");
    mock.release
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

#[test]
fn a_failed_stream_is_not_drained() {
    let mock = serve_keepalive(EMPTY_BODY, true);
    let mut p = OpenAiProvider::new(OpenAiConfig::new(mock.url.clone(), "m", "sk-test"));
    assert!(p.complete(&[]).is_err());
    assert!(wait_for(|| count(&mock.closed) == 1), "connection kept");
    mock.release
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

#[path = "openai_streaming_more_tests.rs"]
mod more;
