//! A stdio MCP server's stderr (#1543): never inherited, so a server's bytes
//! cannot reach the terminal raw (an inline TUI, an approval prompt, OSC 52).
//! The pipe is always drained, so a chatty server never blocks on a full
//! pipe; with `TOLE_VERBOSE=1` each line is shown on tole's stderr, made
//! one-line safe (every control or invisible character escaped visibly) and
//! cut to [`MAX_LINE`] characters, at most [`MAX_LINES`] lines per server;
//! at most [`MAX_LINE_BYTES`] of a line are ever held in memory.

use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};

/// Characters shown of one stderr line.
pub(crate) const MAX_LINE: usize = 400;
/// Lines shown per server process; the rest is drained and dropped.
pub(crate) const MAX_LINES: usize = 200;

/// Bytes kept of one line before it is shown; the rest is read and dropped,
/// so a server that never writes a newline cannot grow tole's memory.
pub(crate) const MAX_LINE_BYTES: usize = MAX_LINE * 4;

/// The line shown for raw stderr bytes `raw` of server `server`; `cut` marks
/// a line whose bytes were already dropped past [`MAX_LINE_BYTES`].
pub(crate) fn shown(server: &str, raw: &[u8], cut: bool) -> String {
    let text = String::from_utf8_lossy(raw);
    let text = text.trim_end_matches(['\n', '\r']);
    let mut line: String = text.chars().take(MAX_LINE).collect();
    if cut || text.chars().nth(MAX_LINE).is_some() {
        line.push('…');
    }
    let server = crate::sanitize::sanitize_one_line(server);
    format!(
        "mcp {server}: {}",
        crate::sanitize::sanitize_one_line(&line)
    )
}

/// Read `stream` to its end, handing at most [`MAX_LINES`] shown lines to
/// `sink` when `show` is set (none otherwise). At most [`MAX_LINE_BYTES`] of
/// a line are kept. A read error ends the drain: the server is gone or its
/// pipe is broken.
pub(crate) async fn drain<R: AsyncRead + Unpin>(
    server: &str,
    stream: R,
    show: bool,
    mut sink: impl FnMut(String),
) {
    let mut reader = BufReader::new(stream);
    let (mut buf, mut cut, mut sent) = (Vec::new(), false, 0usize);
    while let Ok(chunk) = reader.fill_buf().await {
        let eof = chunk.is_empty();
        let nl = chunk.iter().position(|&b| b == b'\n');
        let take = nl.map_or(chunk.len(), |i| i + 1);
        let room = MAX_LINE_BYTES.saturating_sub(buf.len());
        buf.extend_from_slice(&chunk[..take.min(room)]);
        cut |= take > room;
        reader.consume(take);
        if nl.is_some() || (eof && (!buf.is_empty() || cut)) {
            if show && sent < MAX_LINES {
                sink(shown(server, &buf, cut));
                sent += 1;
            }
            (buf, cut) = (Vec::new(), false);
        }
        if eof {
            break;
        }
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
