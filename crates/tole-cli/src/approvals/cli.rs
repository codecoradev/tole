//! `tole approvals`: the command-line client of a running serve's queue (moved out of
//! `approvals.rs`, #1251 size ratchet). `list` prints the rows as serve sends them, how each
//! was decided (#995) included.

use serde_json::{json, Value};

/// Thin std-only HTTP helper for the CLI consumer (tole serve speaks
/// one-request-per-connection `Connection: close` — a raw TcpStream is
/// the dependency-free client).
pub(super) fn http_call(
    url: &str,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> anyhow::Result<(u16, Value)> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream;
    // Issue #246 (rescan #35): the raw-TcpStream transport is plaintext
    // by design (loopback approval daemon, Connection: close). An
    // https:// URL can NEVER be served correctly over it — stripping
    // the scheme silently sent the Bearer token in cleartext. Loud
    // refusal; no downgrade.
    if url.starts_with("https://") {
        return Err(anyhow::anyhow!(
            "approval endpoint {url} uses https:// but the approval HTTP client is a plaintext \
             loopback-only transport — serve the approval daemon over http:// (the bearer token \
             would otherwise cross the wire unencrypted)"
        ));
    }
    // url → host:port (+ optional base path is not supported; the serve
    // face is root-mounted).
    let authority = url
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();
    let mut stream =
        TcpStream::connect(&authority).map_err(|e| anyhow::anyhow!("connect {authority}: {e}"))?;
    let req = match body {
        Some(b) => format!(
            "{method} {path} HTTP/1.1\r\nHost: {authority}\r\n\
             Authorization: Bearer {token}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{b}",
            b.len()
        ),
        None => format!(
            "{method} {path} HTTP/1.1\r\nHost: {authority}\r\n\
             Authorization: Bearer {token}\r\nConnection: close\r\n\r\n"
        ),
    };
    stream
        .write_all(req.as_bytes())
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    let mut payload = String::new();
    loop {
        let mut line = String::new();
        if reader
            .read_line(&mut line)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            == 0
        {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            reader
                .read_to_string(&mut payload)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            break;
        }
    }
    let v = serde_json::from_str(payload.trim()).unwrap_or(Value::Null);
    Ok((code, v))
}

/// CLI entry: `tole approvals list|allow|deny`.
pub fn cli(action: &str, id: Option<&str>, url: &str, token: &str) -> anyhow::Result<()> {
    match action {
        "list" => {
            let (code, v) = http_call(url, token, "GET", "/approvals", None)?;
            if code != 200 {
                anyhow::bail!("serve returned {code}: {v}");
            }
            println!("{}", serde_json::to_string_pretty(&v)?);
            Ok(())
        }
        allow_or_deny @ ("allow" | "deny") => {
            let Some(id) = id else {
                anyhow::bail!("`tole approvals {allow_or_deny}` needs an <id>");
            };
            let body = json!({"decision": allow_or_deny}).to_string();
            let (code, v) = http_call(
                url,
                token,
                "POST",
                &format!("/approvals/{id}/decision"),
                Some(&body),
            )?;
            if !(200..300).contains(&code) {
                anyhow::bail!("serve returned {code}: {v}");
            }
            println!("{}", serde_json::to_string_pretty(&v)?);
            Ok(())
        }
        other => anyhow::bail!("unknown action {other:?} — use list | allow | deny"),
    }
}
