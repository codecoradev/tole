//! #1519: every `web_fetch` lane of the core returns 20,000 characters and
//! says so when it cut, and the whole text only when the host built it with
//! `with_whole_text`. (The only test in this file's process, because it sets
//! `TOLE_WEB_ALLOW_PRIVATE`.)

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use tole_core::tool::Tool;
use tole_core::web::{NginjenFetchTool, WebBackendFetchTool, WebFetchTool};

/// Name, the model's instance, the host's instance, the URL to fetch.
type Lane<'a> = (&'a str, Box<dyn Tool>, Box<dyn Tool>, &'a str);

const TAIL: &str = "the last words of the page";

fn huge_text() -> String {
    format!("{}{TAIL}", "pad ".repeat(140_000))
}

fn long_text() -> String {
    format!("{}{TAIL}", "pad ".repeat(10_000))
}

/// `/page` is plain text, `/short` a short one, `/huge` one over 512 KiB, anything else the JSON
/// envelope of a fetch backend with the long text.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut head = Vec::new();
            let mut buf = [0u8; 4096];
            // the head and, for a POST, the JSON body that ends in `}`
            while let Ok(n) = s.read(&mut buf) {
                head.extend_from_slice(&buf[..n]);
                let post = head.starts_with(b"POST");
                if n == 0 || (!post && head.ends_with(b"\r\n\r\n")) || head.ends_with(b"}") {
                    break;
                }
            }
            let (kind, body) = if head.starts_with(b"GET /page ") {
                ("text/plain", long_text())
            } else if head.starts_with(b"GET /huge ") {
                ("text/plain", huge_text())
            } else if head.starts_with(b"GET /huge-backend?") {
                (
                    "application/json",
                    json!({"content": huge_text()}).to_string(),
                )
            } else if head.starts_with(b"GET /short ") {
                ("text/plain", TAIL.to_string())
            } else {
                (
                    "application/json",
                    json!({"content": long_text()}).to_string(),
                )
            };
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{addr}")
}

/// `(characters, truncated, holds the end of the page)`.
fn shape(out: &Value) -> (usize, bool, bool) {
    let text = out["text"].as_str().unwrap();
    (
        text.chars().count(),
        out["truncated"].as_bool().unwrap(),
        text.contains(TAIL),
    )
}

#[test]
fn a_lane_cuts_and_says_so_unless_the_host_asks_for_the_whole_text() {
    std::env::set_var("TOLE_WEB_ALLOW_PRIVATE", "1");
    let base = serve();
    let page = format!("{base}/page");
    let nginjen = || NginjenFetchTool::new(&base, "key", true);
    let backend = || WebBackendFetchTool::new(format!("{base}/fetch"));
    let direct = WebFetchTool::default;
    let lanes: [Lane; 3] = [
        (
            "direct",
            Box::new(direct()),
            Box::new(direct().with_whole_text(true)),
            &page,
        ),
        (
            "nginjen",
            Box::new(nginjen()),
            Box::new(nginjen().with_whole_text(true)),
            &page,
        ),
        (
            "backend",
            Box::new(backend()),
            Box::new(backend().with_whole_text(true)),
            "https://127.0.0.1/page",
        ),
    ];
    let whole = long_text().chars().count();
    for (name, model, host, url) in &lanes {
        // what a model passes cannot lift the cap
        let input = json!({"url": url, "whole_text": true, "with_whole_text": true});
        let out = model.execute(input).unwrap();
        // 20,000 characters and the mark of the cut
        assert_eq!(shape(&out), (20_001, true, false), "{name}");
        let out = host.execute(json!({"url": url})).unwrap();
        assert_eq!(shape(&out), (whole, false, true), "{name}");
    }
    let short = direct()
        .execute(json!({"url": format!("{base}/short")}))
        .unwrap();
    assert_eq!(shape(&short), (TAIL.len(), false, true));
    // the whole text ends at the byte cap, and the lane says so: `verify_quote`
    // has no other sign that a page was cut
    let out = direct()
        .with_whole_text(true)
        .execute(json!({"url": format!("{base}/huge")}))
        .unwrap();
    assert_eq!(shape(&out), (512 * 1024, true, false));
    let out = WebBackendFetchTool::new(format!("{base}/huge-backend"))
        .with_whole_text(true)
        .execute(json!({"url": "https://127.0.0.1/page"}))
        .unwrap();
    assert_eq!(shape(&out), (512 * 1024, true, false));
    std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
}
