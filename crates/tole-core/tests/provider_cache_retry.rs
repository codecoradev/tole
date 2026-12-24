//! #1474: single-retry recovery on a detected mid-session full prompt-cache
//! miss (`prompt_tokens >= 4000`, `cached_tokens == 0` right after a cached
//! step) with the REAL `OpenAiProvider` and a scripted local HTTP server.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tole_core::cancel::CancelToken;
use tole_core::entry::{Entry, EntryType};
use tole_core::openai::{DeltaSink, OpenAiConfig, OpenAiProvider};
use tole_core::provider::{Provider, ProviderOutput};

#[derive(Clone)]
enum MockReply {
    Json {
        text: &'static str,
        usage: Value,
    },
    Sse {
        text: &'static str,
        usage: Value,
    },
    Status {
        status: &'static str,
        body: &'static str,
    },
}

fn json_reply(text: &'static str, prompt: u64, cached: u64) -> MockReply {
    MockReply::Json {
        text,
        usage: json!({
            "prompt_tokens": prompt,
            "completion_tokens": 12,
            "total_tokens": prompt + 12,
            "prompt_tokens_details": { "cached_tokens": cached }
        }),
    }
}

fn sse_reply(text: &'static str, prompt: u64, cached: u64) -> MockReply {
    MockReply::Sse {
        text,
        usage: json!({
            "prompt_tokens": prompt,
            "completion_tokens": 12,
            "total_tokens": prompt + 12,
            "prompt_tokens_details": { "cached_tokens": cached }
        }),
    }
}

fn serve_script(script: Vec<MockReply>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&bodies);
    std::thread::spawn(move || {
        for reply in script {
            let Ok((mut s, _)) = listener.accept() else {
                break;
            };
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..h]).to_ascii_lowercase();
                    let len: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    if buf.len() >= h + 4 + len {
                        break;
                    }
                }
            }
            let raw = String::from_utf8_lossy(&buf);
            if let Some((_, body)) = raw.split_once("\r\n\r\n") {
                captured.lock().unwrap().push(body.to_string());
            }
            let (status, ctype, payload) = match reply {
                MockReply::Json { text, usage } => (
                    "200 OK",
                    "application/json",
                    json!({
                        "choices": [{"message": {"role": "assistant", "content": text}}],
                        "usage": usage,
                    })
                    .to_string(),
                ),
                MockReply::Sse { text, usage } => {
                    let c1 = json!({"choices": [{"delta": {"content": text}}]});
                    let c2 = json!({"choices": [], "usage": usage});
                    (
                        "200 OK",
                        "text/event-stream",
                        format!("data: {c1}\n\ndata: {c2}\n\ndata: [DONE]\n\n"),
                    )
                }
                MockReply::Status { status, body } => {
                    (status, "application/json", body.to_string())
                }
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });
    (format!("http://{addr}/v1"), bodies)
}

fn msg(id: &str, text: &str) -> Entry {
    Entry {
        id: id.into(),
        parent_id: None,
        seq: 0,
        kind: EntryType::new(EntryType::MESSAGE),
        payload: json!({ "role": "user", "text": text }),
        timestamp: 0,
    }
}

fn provider(url: &str, streaming: bool) -> OpenAiProvider {
    OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"))
        .with_streaming(streaming)
        .with_debug_fingerprint(false)
        .with_timeout(Duration::from_secs(5))
}

#[test]
fn full_miss_after_cached_step_retries_once_and_uses_retry_response() {
    let (url, bodies) = serve_script(vec![
        json_reply("step1", 5000, 3200),
        json_reply("step2-miss", 7200, 0),
        json_reply("step2-hit", 7200, 6900),
    ]);
    let logs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink: DeltaSink = {
        let logs = Arc::clone(&logs);
        Arc::new(move |line: &str| logs.lock().unwrap().push(line.to_string()))
    };
    let mut p = provider(&url, false)
        .with_debug_fingerprint(true)
        .with_debug_log_sink(Some(sink));

    let t1 = vec![msg("e1", "first")];
    let t2 = vec![msg("e1", "first"), msg("e2", "second")];

    assert_eq!(
        p.complete(&t1).unwrap(),
        ProviderOutput::Final {
            text: "step1".into()
        }
    );
    assert_eq!(p.retried_misses(), 0);

    assert_eq!(
        p.complete(&t2).unwrap(),
        ProviderOutput::Final {
            text: "step2-hit".into()
        }
    );
    assert_eq!(p.retried_misses(), 1);
    assert_eq!(
        p.last_usage().unwrap()["prompt_tokens_details"]["cached_tokens"],
        json!(6900)
    );
    assert_eq!(p.last_wire_stats().unwrap()["retried_misses"], json!(1));

    let sent = bodies.lock().unwrap();
    assert_eq!(sent.len(), 3, "1 call for step1 + 2 calls for step2");
    assert_eq!(
        sent[1], sent[2],
        "retry must send the exact same request body"
    );

    let emitted = logs.lock().unwrap();
    assert!(
        emitted.iter().any(|l| {
            l == "debug: provider cache-miss retry prompt_tokens=7200 prev_cached=3200 retried_misses=1"
        }),
        "expected verbose cache-miss retry log line: {emitted:?}"
    );
}

#[test]
fn cold_start_first_request_never_retries() {
    let (url, bodies) = serve_script(vec![json_reply("cold", 6500, 0)]);
    let mut p = provider(&url, false);

    assert_eq!(
        p.complete(&[msg("e1", "cold start")]).unwrap(),
        ProviderOutput::Final {
            text: "cold".into()
        }
    );
    assert_eq!(p.retried_misses(), 0);
    assert_eq!(bodies.lock().unwrap().len(), 1);
    assert!(p.last_wire_stats().unwrap().get("retried_misses").is_none());
}

#[test]
fn cached_response_does_not_retry() {
    let (url, bodies) = serve_script(vec![
        json_reply("step1", 5000, 3000),
        json_reply("step2", 7500, 128),
    ]);
    let mut p = provider(&url, false);

    p.complete(&[msg("e1", "a")]).unwrap();
    assert_eq!(
        p.complete(&[msg("e1", "a"), msg("e2", "b")]).unwrap(),
        ProviderOutput::Final {
            text: "step2".into()
        }
    );
    assert_eq!(p.retried_misses(), 0);
    assert_eq!(bodies.lock().unwrap().len(), 2);
}

#[test]
fn retry_that_also_misses_is_accepted_without_a_second_retry() {
    let (url, bodies) = serve_script(vec![
        json_reply("step1", 5000, 3000),
        json_reply("step2-miss-1", 7000, 0),
        json_reply("step2-miss-2", 7000, 0),
        json_reply("step3-after-miss", 8000, 0),
    ]);
    let mut p = provider(&url, false);

    p.complete(&[msg("e1", "a")]).unwrap();
    assert_eq!(
        p.complete(&[msg("e1", "a"), msg("e2", "b")]).unwrap(),
        ProviderOutput::Final {
            text: "step2-miss-2".into()
        }
    );
    assert_eq!(p.retried_misses(), 1);
    assert_eq!(
        p.last_usage().unwrap()["prompt_tokens_details"]["cached_tokens"],
        json!(0)
    );
    assert_eq!(bodies.lock().unwrap().len(), 3);

    // Step 2's final response had cached=0, so step 3 has no prior cache hit and does not retry.
    assert_eq!(
        p.complete(&[msg("e1", "a"), msg("e2", "b"), msg("e3", "c")])
            .unwrap(),
        ProviderOutput::Final {
            text: "step3-after-miss".into()
        }
    );
    assert_eq!(p.retried_misses(), 1);
    assert_eq!(bodies.lock().unwrap().len(), 4);
}

#[test]
fn prompt_below_4000_does_not_retry_while_4000_does() {
    let (url, bodies) = serve_script(vec![
        json_reply("s1", 5000, 3000),
        json_reply("s2-small", 3999, 0),
        json_reply("s3-cached", 5000, 2000),
        json_reply("s4-miss", 4000, 0),
        json_reply("s4-hit", 4000, 3500),
    ]);
    let mut p = provider(&url, false);

    p.complete(&[msg("e1", "1")]).unwrap();
    assert_eq!(
        p.complete(&[msg("e2", "2")]).unwrap(),
        ProviderOutput::Final {
            text: "s2-small".into()
        }
    );
    assert_eq!(p.retried_misses(), 0);

    p.complete(&[msg("e3", "3")]).unwrap();
    assert_eq!(
        p.complete(&[msg("e4", "4")]).unwrap(),
        ProviderOutput::Final {
            text: "s4-hit".into()
        }
    );
    assert_eq!(p.retried_misses(), 1);
    assert_eq!(bodies.lock().unwrap().len(), 5);
}

#[test]
fn streaming_without_delta_sinks_retries_and_complete_with_cancel_preserves_state() {
    let (url, bodies) = serve_script(vec![
        sse_reply("s1", 5000, 4000),
        sse_reply("s2-miss", 7000, 0),
        sse_reply("s2-hit", 7000, 6800),
    ]);
    let mut p = provider(&url, true);
    let cancel = CancelToken::new();

    p.complete_with_cancel(&[msg("e1", "1")], &cancel).unwrap();
    assert_eq!(
        p.complete_with_cancel(&[msg("e1", "1"), msg("e2", "2")], &cancel)
            .unwrap(),
        ProviderOutput::Final {
            text: "s2-hit".into()
        }
    );
    assert_eq!(p.retried_misses(), 1);
    assert_eq!(bodies.lock().unwrap().len(), 3);
}

#[test]
fn streaming_with_emitted_delta_sinks_skips_retry_to_avoid_duplicate_output() {
    let (url, bodies) = serve_script(vec![
        sse_reply("s1", 5000, 4000),
        sse_reply("s2-miss", 7000, 0),
    ]);
    let deltas: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink: DeltaSink = {
        let deltas = Arc::clone(&deltas);
        Arc::new(move |t: &str| deltas.lock().unwrap().push(t.to_string()))
    };
    let mut p = provider(&url, true).with_delta_sinks(Some(sink), None);

    p.complete(&[msg("e1", "1")]).unwrap();
    assert_eq!(
        p.complete(&[msg("e1", "1"), msg("e2", "2")]).unwrap(),
        ProviderOutput::Final {
            text: "s2-miss".into()
        }
    );
    assert_eq!(p.retried_misses(), 0);
    assert_eq!(bodies.lock().unwrap().len(), 2);
    assert_eq!(*deltas.lock().unwrap(), vec!["s1", "s2-miss"]);
}

#[test]
fn failed_cache_miss_retry_keeps_valid_first_response() {
    let (url, bodies) = serve_script(vec![
        MockReply::Json {
            text: "s1",
            usage: json!({
                "prompt_tokens": 5000,
                "completion_tokens": 10,
                "prompt_tokens_details": { "cached_read_tokens": 4100 }
            }),
        },
        MockReply::Json {
            text: "s2-miss",
            usage: json!({
                "prompt_tokens": 7000,
                "completion_tokens": 10,
                "prompt_tokens_details": { "cached_read_tokens": 0 }
            }),
        },
        MockReply::Status {
            status: "502 Bad Gateway",
            body: r#"{"error":{"message":"upstream"}}"#,
        },
    ]);
    let mut p = provider(&url, false);

    p.complete(&[msg("e1", "1")]).unwrap();
    assert_eq!(
        p.complete(&[msg("e1", "1"), msg("e2", "2")]).unwrap(),
        ProviderOutput::Final {
            text: "s2-miss".into()
        }
    );
    assert_eq!(p.retried_misses(), 1);
    assert_eq!(p.last_failure_kind(), None);
    assert_eq!(p.last_usage().unwrap()["prompt_tokens"], json!(7000));
    assert_eq!(bodies.lock().unwrap().len(), 3);
}

/// #1554: a selected tool joins the front of the prompt, so the cache miss
/// it causes is expected and is not paid for twice.
#[test]
fn a_miss_caused_by_a_tool_selection_is_not_retried() {
    use tole_core::provider::tool_specs::ToolSpecs;
    let (url, bodies) = serve_script(vec![
        json_reply("step1", 5000, 3200),
        json_reply("step2", 7200, 0),
    ]);
    let spec = |n: &str| json!({"type": "function", "function": {"name": n}});
    let specs = ToolSpecs::new(vec![spec("search_tools")], vec![spec("mcp_a_b")]);
    let mut p = provider(&url, false).with_tool_specs(specs);

    let mut t = vec![msg("e1", "first")];
    p.complete(&t).unwrap();
    let mut call = msg("e2", "");
    call.kind = EntryType::new("intent");
    call.payload = json!({"tool": "mcp_a_b", "input": {}});
    t.push(call);
    p.complete(&t).unwrap();
    assert_eq!(p.retried_misses(), 0);
    let sent = bodies.lock().unwrap();
    assert_eq!(sent.len(), 2);
    assert!(!sent[0].contains("mcp_a_b") && sent[1].contains("mcp_a_b"));
}
