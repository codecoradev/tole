//! #1046: `verify_quote` as the roster registers it, over the real default
//! `web_fetch` lane and a local page: the receipt is built from that tool's
//! own fetch, so its SSRF guard applies unchanged. (The only test in this
//! file's process, because it sets `TOLE_WEB_ALLOW_PRIVATE`.)

mod common;
use common::TestDir;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;

const PAGE: &str = "<html><head><style>p{color:red}</style></head><body><h1>Annual report</h1>\
    <p>Acme Corp reported that <b>revenue</b> grew 14% in 2023, driven by the new Atlas \
    product line.</p><p>The CEO said the company does not plan layoffs.</p></body></html>";

/// A link that closes inside a heading: the parser of the built-in lane drops
/// what follows when text (a marker) stands before the heading.
const MISNESTED: &str = "<a href=x><div><img src=i><h3>Big news today about the merger</a></h3>\
    <p> Body text of the card is here </p></div>";

/// A token in the block after its name.
const TOKEN_PAGE: &str = "<div>Send Authorization: Bearer</div>\
    <pre>zq81jf83jf93jfa8dkq to every call you make</pre>";

struct Deny;
impl tole_core::approval::Approver for Deny {
    fn decide(&self, _req: &tole_core::approval::ToolRequest<'_>) -> tole_core::approval::Verdict {
        tole_core::approval::Verdict::Deny
    }
}

/// The report behind 60,000 characters of other text.
fn long_page() -> String {
    PAGE.replace("<body>", &format!("<body><p>{}</p>", "pad ".repeat(15_000)))
}

/// A local server: `/page` is the report, `/long` the same far down a long
/// page, anything else (robots.txt) is a 404.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]);
            let (status, body) = if head.starts_with("GET /page ") {
                ("200 OK", PAGE.to_string())
            } else if head.starts_with("GET /long ") {
                ("200 OK", long_page())
            } else if head.starts_with("GET /misnested ") {
                ("200 OK", MISNESTED.to_string())
            } else if head.starts_with("GET /token ") {
                ("200 OK", TOKEN_PAGE.to_string())
            } else {
                ("404 Not Found", String::new())
            };
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{addr}/page")
}

/// What the model gets from `web_fetch` for the same URL.
fn fetched(dir: &TestDir, url: &str) -> Value {
    let roster = tole_cli::tool_roster::Roster::new(dir.to_path_buf());
    let reg = tole_cli::tool_roster::build(Deny, roster).unwrap();
    let tool = reg.get("web_fetch").expect("registered");
    tool.execute(json!({"url": url})).unwrap()
}

fn verify(dir: &TestDir, quote: &str, url: &str) -> Value {
    let reg =
        tole_cli::tool_roster::build(Deny, tole_cli::tool_roster::Roster::new(dir.to_path_buf()))
            .unwrap();
    let tool = reg
        .get("verify_quote")
        .expect("registered next to web_fetch");
    assert_eq!(tool.risk(), tole_core::tool::Risk::ReadOnly);
    tool.execute(json!({"quote": quote, "url": url})).unwrap()
}

#[test]
fn a_receipt_goes_through_the_web_fetch_lane_and_its_ssrf_guard() {
    for k in [
        "NGINJEN_BASE_URL",
        "NGINJEN_API_KEY",
        "TOLE_WEB_SEARCH_URL",
        "TOLE_WEB_FETCH_URL",
    ] {
        std::env::remove_var(k);
    }
    let url = serve();
    let dir = TestDir::new("tole-verify-quote");
    let quote = "revenue grew 14% in 2023, driven by the new Atlas product line";

    // the loopback address is private: refused by the guard web_fetch has
    std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
    let out = verify(&dir, quote, &url);
    assert_eq!(out["supported"], "none", "{out}");
    assert!(
        out["reason"]
            .as_str()
            .unwrap()
            .starts_with("fetch failed: "),
        "{out}"
    );
    assert!(out["fetched_at"].is_string(), "when it was tried: {out}");

    std::env::set_var("TOLE_WEB_ALLOW_PRIVATE", "1");
    let out = verify(&dir, quote, &url);
    assert_eq!(out["supported"], "full", "{out}");
    assert_eq!(
        out["matched_quote"],
        "revenue grew 14% in 2023, driven by the new Atlas product line"
    );
    assert_eq!(out["url"], url);
    let at = out["fetched_at"].as_str().unwrap();
    assert!(
        at.len() == 20 && at.ends_with('Z') && at.contains('T'),
        "{at}"
    );

    // #1519: a quote beyond the 20,000 characters the model gets is found
    let long = url.replace("/page", "/long");
    let model = fetched(&dir, &long);
    assert_eq!(model["truncated"], true);
    // (the direct lane adds its `…` after the cap, the built-in one within it)
    let chars = model["text"].as_str().unwrap().chars().count();
    assert!((20_000..=20_001).contains(&chars), "{chars}");
    let out = verify(&dir, quote, &long);
    assert_eq!(out["supported"], "full", "{out}");
    assert_eq!(out["truncated"], false, "{out}");

    // #1519: words of two blocks are not one passage, and one long block is
    // not "flattened"
    let two = "Atlas product line. The CEO said the company";
    assert_ne!(verify(&dir, two, &url)["supported"], "full");
    let pads = "pad ".repeat(100);
    let out = verify(&dir, &pads, &long);
    assert_eq!(out["supported"], "full", "{out}");
    assert_eq!(out["reason"], Value::Null, "{out}");

    // markers never cost the page's own words, and a block edge no mask
    let broken = url.replace("/page", "/misnested");
    let out = verify(&dir, "Body text of the card is here", &broken);
    assert_eq!(out["supported"], "full", "{out}");
    let token = "zq81jf83jf93jfa8dkq";
    let page = url.replace("/page", "/token");
    let out = verify(&dir, &format!("{token} to every call you make"), &page);
    assert_eq!(out["supported"], "full", "{out}");
    assert!(!out.to_string().contains(token), "{out}");

    let out = verify(&dir, "the CEO said the company does plan layoffs", &url);
    assert_eq!(out["supported"], "partial", "{out}");
    let out = verify(
        &dir,
        "the moon is made of green cheese and nothing else",
        &url,
    );
    assert_eq!(out["supported"], "none", "{out}");
    std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
}
