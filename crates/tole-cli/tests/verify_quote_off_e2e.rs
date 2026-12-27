//! #1519: the binary reads `verify_quote` from the config at start-up. A
//! stand-in provider records what the model would be offered.

mod common;
use common::TestDir;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Stdio;
use std::sync::mpsc::{channel, Receiver};

/// A provider that refuses every request and hands on each request text.
fn provider() -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let (mut raw, mut buf) = (Vec::new(), [0u8; 65536]);
            loop {
                let n = s.read(&mut buf).unwrap_or(0);
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw);
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    if n == 0 {
                        break;
                    }
                    continue;
                };
                let head = head.to_ascii_lowercase();
                let want = head
                    .split_once("content-length:")
                    .and_then(|(_, v)| v.lines().next()?.trim().parse().ok())
                    .unwrap_or(0);
                if n == 0 || body.len() >= want {
                    break;
                }
            }
            let _ = tx.send(String::from_utf8_lossy(&raw).into_owned());
            let _ = write!(
                s,
                "HTTP/1.1 400 Bad Request\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
        }
    });
    (format!("http://{addr}/v1"), rx)
}

/// What one `tole run` sends when the user config is `config`.
fn offered(tag: &str, config: &str) -> String {
    let dir = TestDir::new(&format!("tole-vq-e2e-{tag}"));
    let (base, seen) = provider();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("tole")).unwrap();
    std::fs::write(home.join("tole").join("config.toml"), config).unwrap();
    let env = [
        ("TOLE_BASE_URL", base.as_str()),
        ("TOLE_MODEL", "mock-model"),
        ("TOLE_API_KEY", "sk-test"),
    ];
    let out = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &home, &env)
        .args(["run", "-s", dir.join("sessions").to_str().unwrap(), "hi"])
        .current_dir(&*dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let request = seen.try_iter().find(|r| r.contains("\"tools\""));
    request.unwrap_or_else(|| panic!("no turn: {}", String::from_utf8_lossy(&out.stderr)))
}

#[test]
fn a_run_offers_verify_quote_unless_the_user_config_says_no() {
    let off = offered("off", "verify_quote = false\n");
    assert!(off.contains("web_fetch") && !off.contains("verify_quote"));
    assert!(offered("on", "").contains("verify_quote"));
}
