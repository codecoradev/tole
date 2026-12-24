//! `tole discuss start --allow-web` and `--parallel` through the real binary
//! (#902): the provider is offered `web_search`, its tool call goes to the
//! owner's configured backend, and the source lands in the ledger.

mod common;
use common::TestDir;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Output;
use std::sync::{Arc, Mutex};

const SECRET: &str = "discuss-web-secret-0123456789";

/// An HTTP server that answers every request with `answer(first line, body)`
/// as JSON; each connection has its own thread.
fn spawn(answer: impl Fn(&str, &Value) -> Value + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let answer = Arc::clone(&answer);
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 65536];
                loop {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    buf.extend_from_slice(&chunk[..n]);
                    let head = buf.windows(4).position(|w| w == b"\r\n\r\n");
                    let body = head.map(|h| serde_json::from_slice::<Value>(&buf[h + 4..]));
                    let get = buf.starts_with(b"GET");
                    if n > 0 && !matches!(body, Some(ref b) if get || b.is_ok()) {
                        continue;
                    }
                    let first = String::from_utf8_lossy(&buf);
                    let first = first.lines().next().unwrap_or("").to_string();
                    let body = body.and_then(Result::ok).unwrap_or(Value::Null);
                    let data = answer(&first, &body).to_string();
                    let head =
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close";
                    let _ = write!(s, "{head}\r\nContent-Length: {}\r\n\r\n{data}", data.len());
                    return;
                }
            });
        }
    });
    format!("http://{addr}")
}

fn provider(offered: Arc<Mutex<Vec<Value>>>) -> String {
    let base = spawn(move |_, body| {
        let text = |role: &str| -> String {
            let all = body["messages"].as_array().cloned().unwrap_or_default();
            let m = all.iter().find(|m| m["role"] == role).cloned();
            m.unwrap_or_default()["content"]
                .as_str()
                .unwrap_or("")
                .into()
        };
        let user = text("user");
        let mut message = json!({"role": "assistant", "content": "use sqlite"});
        if text("system").contains("against its acceptance criteria") {
            let e = user.lines().find_map(|l| l.strip_prefix("entry "));
            let e = e.and_then(|l| l.split(' ').next()).unwrap_or("e1");
            message["content"] = json!([{"met": true, "evidence": [e]}]).to_string().into();
        } else {
            offered.lock().unwrap().push(body["tools"].clone());
            if body["tools"].is_array() && user.contains("You are `coder`") {
                let args = json!({"query": format!("sqlite {SECRET}")}).to_string();
                message = json!({"role": "assistant", "content": null, "tool_calls": [{
                    "id": "t1", "type": "function",
                    "function": {"name": "web_search", "arguments": args}}]});
            }
        }
        json!({"id": "c", "object": "chat.completion", "created": 1, "model": "mock",
            "choices": [{"index": 0, "finish_reason": "stop", "message": message}],
            "usage": {"prompt_tokens": 120, "completion_tokens": 30, "total_tokens": 150}})
    });
    format!("{base}/v1")
}

fn run(home: &TestDir, vars: &[(&str, &str)], extra: &[&str]) -> Output {
    let mut c = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), home, &[]);
    c.args(["discuss", "start", "--id", "pick-db", "--budget", "100000"])
        .args([
            "--question",
            "Which database?",
            "--criterion",
            "one is named",
        ])
        .args(["--participant", "coder", "--participant", "ops"])
        .args(extra)
        .current_dir(&**home)
        .env("TOLE_NO_UPDATE_CHECK", "1")
        .env("DISCUSS_WEB_TOKEN", SECRET)
        .env("TOLE_MODEL", "mock")
        .env("TOLE_API_KEY", "k");
    for v in [
        "TOLE_WEB_SEARCH_URL",
        "NGINJEN_BASE_URL",
        "NGINJEN_API_KEY",
        "TOLE_DISCUSSION_WEB",
        "TOLE_DISCUSSION_PARALLEL",
    ] {
        c.env_remove(v);
    }
    c.envs(vars.iter().copied());
    c.output().unwrap()
}

fn said(o: &Output) -> String {
    let (a, b) = (&o.stdout, &o.stderr);
    format!(
        "{}{}",
        String::from_utf8_lossy(a),
        String::from_utf8_lossy(b)
    )
}

#[test]
fn a_participant_searches_through_the_owners_backend_and_the_source_is_recorded() {
    let home = TestDir::new("tole-discuss-web");
    std::fs::create_dir_all(home.join("tole")).unwrap();
    let cfg = "[profiles.coder]\n[profiles.ops]\n";
    std::fs::write(home.join("tole/config.toml"), cfg).unwrap();
    let offered: Arc<Mutex<Vec<Value>>> = Arc::default();
    let base = provider(Arc::clone(&offered));
    let queries: Arc<Mutex<Vec<String>>> = Arc::default();
    let q = Arc::clone(&queries);
    let search = spawn(move |first, _| {
        q.lock().unwrap().push(first.to_string());
        json!({"results": [{"title": "SQLite", "url": "https://sqlite.example/when",
            "snippet": "one node"}]})
    });

    // No backend, a bad switch, no --allow-web: refused, nothing written.
    let base = ("TOLE_BASE_URL", base.as_str());
    let two = ["--web-budget-per-participant", "2"];
    let web = [two[0], two[1], "--allow-web", "--parallel"];
    for (vars, extra, why) in [
        (vec![base], &web[..], "no search backend"),
        (vec![base], &two[..], "needs --allow-web"),
        (
            vec![base, ("TOLE_DISCUSSION_PARALLEL", "maybe")],
            &[][..],
            "expected 1 or 0",
        ),
    ] {
        let o = run(&home, &vars, extra);
        assert!(
            !o.status.success() && said(&o).contains(why),
            "{}",
            said(&o)
        );
    }
    assert!(offered.lock().unwrap().is_empty());
    // A malformed backend turns the searches off, not `tole discuss`.
    let broken = ("TOLE_WEB_SEARCH_METHOD", "PUT");
    let url = ("TOLE_WEB_SEARCH_URL", "http://127.0.0.1:1/");
    let o = run(&home, &[base, url, broken], &["--dry-run"]);
    assert!(o.status.success(), "{}", said(&o));
    let o = run(&home, &[base, url, broken], &web);
    assert!(!o.status.success() && said(&o).contains("no search backend"));

    let o = run(&home, &[base, ("TOLE_WEB_SEARCH_URL", &search)], &web);
    let text = said(&o);
    assert!(o.status.success(), "{text}");
    assert!(text.contains("Engine: parallel"), "{text}");
    assert!(text.contains("may make 2 searches"), "{text}");
    let queries = queries.lock().unwrap().clone();
    assert_eq!(queries.len(), 2, "{queries:?}");
    assert!(queries.iter().all(|q| !q.contains(SECRET)), "{queries:?}");
    // Offered twice to coder and once to ops, then no longer.
    let offered = offered.lock().unwrap().clone();
    let tools: Vec<&Value> = offered.iter().filter(|t| t.is_array()).collect();
    assert_eq!((offered.len(), tools.len()), (4, 3));
    assert_eq!(tools[0].as_array().unwrap().len(), 1);
    assert_eq!(tools[0][0]["function"]["name"], "web_search");
    let ledger = std::fs::read_to_string(home.join("tole/discussions/pick-db.jsonl")).unwrap();
    assert_eq!(ledger.matches(r#""what":"web-coder""#).count(), 2);
    assert!(ledger.contains("[web-source: https://sqlite.example/when]"));
    assert!(!ledger.contains(SECRET) && ledger.contains(r#""parallel":true"#));
}
