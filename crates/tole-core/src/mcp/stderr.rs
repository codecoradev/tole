//! A stdio MCP server's stderr (#1543): never inherited, so a server's bytes
//! cannot reach the terminal raw (an inline TUI, an approval prompt, OSC 52).
//! The pipe is always drained, so a chatty server never blocks on a full
//! pipe; with `TOLE_VERBOSE=1` each line is shown on tole's stderr, made
//! one-line safe (every control or invisible character escaped visibly) and
//! cut to [`MAX_LINE`] characters, at most [`MAX_LINES`] lines per server.

use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};

/// Characters shown of one stderr line.
pub(crate) const MAX_LINE: usize = 400;
/// Lines shown per server process; the rest is drained and dropped.
pub(crate) const MAX_LINES: usize = 200;

/// The line shown for raw stderr bytes `raw` of server `server`.
pub(crate) fn shown(server: &str, raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let text = text.trim_end_matches(['\n', '\r']);
    let mut cut: String = text.chars().take(MAX_LINE).collect();
    if text.chars().nth(MAX_LINE).is_some() {
        cut.push('…');
    }
    let server = crate::sanitize::sanitize_one_line(server);
    format!("mcp {server}: {}", crate::sanitize::sanitize_one_line(&cut))
}

/// Read `stream` to its end, handing at most [`MAX_LINES`] shown lines to
/// `sink` when `show` is set (none otherwise). A read error ends the drain:
/// the server is gone or its pipe is broken.
pub(crate) async fn drain<R: AsyncRead + Unpin>(
    server: &str,
    stream: R,
    show: bool,
    mut sink: impl FnMut(String),
) {
    let mut reader = BufReader::new(stream);
    let (mut buf, mut sent) = (Vec::new(), 0usize);
    while let Ok(n) = reader.read_until(b'\n', &mut buf).await {
        if n == 0 {
            break;
        }
        if show && sent < MAX_LINES {
            sink(shown(server, &buf));
            sent += 1;
        }
        buf.clear();
    }
}

/// Drain a spawned server's stderr in the background (needs a tokio runtime).
pub(crate) fn spawn_drain(server: String, stream: Option<tokio::process::ChildStderr>) {
    let Some(stream) = stream else { return };
    use crate::sandbox::report::{verbose_value, VERBOSE_ENV};
    let show = std::env::var(VERBOSE_ENV).is_ok_and(|v| verbose_value(&v));
    tokio::spawn(async move { drain(&server, stream, show, |l| eprintln!("{l}")).await });
}

#[cfg(test)]
#[path = "../../tests/unit/mcp_stderr_tests.rs"]
mod tests;
