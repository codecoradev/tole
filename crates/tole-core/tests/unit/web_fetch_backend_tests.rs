//! `web_fetch` through a configured backend (#532). Included by `src/web.rs`.

use super::tests::{lookup, mock_backend, ENV_LOCK};
use super::text_cap::TEXT_CAP_CHARS;
use super::*;

fn fetch_tool(addr: std::net::SocketAddr, extra: &[(&str, &str)]) -> WebBackendFetchTool {
    let url = format!("http://{addr}/fetch");
    let mut pairs = vec![(FETCH_URL_ENV, url.as_str())];
    pairs.extend_from_slice(extra);
    WebBackendFetchTool::from_lookup(&lookup(&pairs))
        .unwrap()
        .unwrap()
}

#[test]
fn fetch_backend_is_off_unless_configured_and_bad_config_fails() {
    assert!(WebBackendFetchTool::from_lookup(&lookup(&[]))
        .unwrap()
        .is_none());
    assert!(
        WebBackendFetchTool::from_lookup(&lookup(&[(FETCH_URL_ENV, "  ")]))
            .unwrap()
            .is_none()
    );
    for (k, v, needle) in [
        (FETCH_URL_ENV, "ftp://x", "expected an http(s) URL"),
        (FETCH_METHOD_ENV, "PUT", "expected GET or POST"),
        (FETCH_HEADERS_ENV, "Host=x", "cannot be configured"),
        (FETCH_HEADERS_ENV, "A=${NOPE}", "`${NOPE}` is not set"),
        (FETCH_FIELDS_ENV, "text=body", "unknown field `text`"),
        (FETCH_FIELDS_ENV, "content=", "names no backend field"),
    ] {
        let mut pairs = vec![(FETCH_URL_ENV, "http://b/f")];
        pairs.push((k, v));
        let e = WebBackendFetchTool::from_lookup(&lookup(&pairs))
            .err()
            .unwrap();
        assert!(
            e.contains(needle) && e.contains("TOLE_WEB_FETCH"),
            "{v:?} -> {e}"
        );
    }
}

/// Targets that must never reach a remote backend are refused first:
/// the mock backend must not even see a connection.
#[test]
fn fetch_backend_refuses_bad_targets_before_sending_anything() {
    let _env = ENV_LOCK.lock().unwrap();
    std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let t = fetch_tool(addr, &[]);
    for target in [
        "http://example.com/",
        "https://user:pw@example.com/",
        "https://u@example.com/",
        "https://127.0.0.1/x",
        "https://localhost/x",
        "https://10.1.2.3/x",
        "https://169.254.169.254/latest",
        "file:///etc/passwd",
        "ftp://example.com/",
    ] {
        assert!(t.execute(json!({"url": target})).is_err(), "{target}");
    }
    assert!(t.execute(json!({})).is_err());
    assert!(
        listener.accept().is_err(),
        "a refused target reached the backend"
    );
}

#[test]
fn fetch_backend_get_sends_encoded_target_and_headers_only_to_backend() {
    let _env = ENV_LOCK.lock().unwrap();
    std::env::set_var("TOLE_WEB_ALLOW_PRIVATE", "1");
    let (addr, rx) = mock_backend(200, json!({"page": "hello <b>world</b>"}).to_string());
    let t = fetch_tool(
        addr,
        &[
            (FETCH_HEADERS_ENV, "Authorization=Bearer ${KEY}"),
            (FETCH_FIELDS_ENV, "content=page"),
            ("KEY", "sekret-1"),
        ],
    );
    let out = t.execute(json!({"url": "https://127.0.0.1/a?x=1&y=2"}));
    std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
    let out = out.unwrap();
    assert_eq!(out["text"], "hello <b>world</b>");
    assert_eq!(out["truncated"], false);
    assert_eq!(out["url"], "https://127.0.0.1/a?x=1&y=2");
    let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let line = req.lines().next().unwrap();
    assert!(line.starts_with("GET /fetch?url=https"), "{line}");
    assert!(
        line.contains("%26y%3D2") && !line.contains("&y=2"),
        "{line}"
    );
    assert!(req
        .to_ascii_lowercase()
        .contains("authorization: bearer sekret-1"));
    // Neither the description nor the spec carries the credential.
    let shown = format!(
        "{} {}",
        t.describe(&json!({"url": "https://x"})),
        t.summary()
    );
    assert!(!shown.contains("sekret-1"));
}

#[test]
fn fetch_backend_post_sends_json_and_errors_never_echo_headers() {
    let _env = ENV_LOCK.lock().unwrap();
    std::env::set_var("TOLE_WEB_ALLOW_PRIVATE", "1");
    let (addr, rx) = mock_backend(200, json!({"content": "ok"}).to_string());
    let t = fetch_tool(addr, &[(FETCH_METHOD_ENV, "POST")]);
    let out = t.execute(json!({"url": "https://127.0.0.1/p"})).unwrap();
    assert_eq!(out["text"], "ok");
    let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(req.starts_with("POST /fetch "), "{req}");
    let body: Value = serde_json::from_str(&req[req.find("\r\n\r\n").unwrap() + 4..]).unwrap();
    assert_eq!(body, json!({"url": "https://127.0.0.1/p"}));
    // A failing backend: the error names the status, not the secret.
    let (addr, _rx) = mock_backend(500, "{}".into());
    let t = fetch_tool(
        addr,
        &[(FETCH_HEADERS_ENV, "X-Key=${K}"), ("K", "sekret-2")],
    );
    let e = t
        .execute(json!({"url": "https://127.0.0.1/p"}))
        .err()
        .unwrap();
    std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
    assert!(e.contains("500") && !e.contains("sekret-2"), "{e}");
}

#[test]
fn fetch_backend_output_is_capped_and_shape_checked() {
    let _env = ENV_LOCK.lock().unwrap();
    std::env::set_var("TOLE_WEB_ALLOW_PRIVATE", "1");
    // Over the byte cap but inside the envelope bound: truncated.
    let big = "é".repeat(FETCH_CAP_BYTES / 2 + 1000);
    let (addr, _rx) = mock_backend(200, json!({"content": big}).to_string());
    let out = fetch_tool(addr, &[])
        .execute(json!({"url": "https://127.0.0.1/p"}))
        .unwrap();
    assert_eq!(out["truncated"], true);
    assert!(out["text"].as_str().unwrap().chars().count() <= 20_001);
    // Between the character cap and the byte cap: still truncated.
    let mid = "a".repeat(TEXT_CAP_CHARS + 500);
    let (addr, _rx) = mock_backend(200, json!({"content": mid}).to_string());
    let out = fetch_tool(addr, &[])
        .execute(json!({"url": "https://127.0.0.1/p"}))
        .unwrap();
    assert_eq!(out["truncated"], true, "cut to 20k chars must say so");
    // Under both caps: complete.
    let (addr, _rx) = mock_backend(200, json!({"content": "short"}).to_string());
    let out = fetch_tool(addr, &[])
        .execute(json!({"url": "https://127.0.0.1/p"}))
        .unwrap();
    assert_eq!(out["truncated"], false);
    // No such field, not JSON, and an oversize envelope are errors.
    for (body, needle) in [
        (
            json!({"other": "x"}).to_string(),
            "no string field `content`",
        ),
        ("<html>".to_string(), "non-JSON"),
        ("x".repeat(FETCH_CAP_BYTES * 2 + 10), "too large"),
    ] {
        let (addr, _rx) = mock_backend(200, body);
        let e = fetch_tool(addr, &[])
            .execute(json!({"url": "https://127.0.0.1/p"}))
            .err()
            .unwrap();
        assert!(e.contains(needle), "{needle}: {e}");
    }
    std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
}
