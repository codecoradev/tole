//! The `--token-fd` credential reader of the serve transport (#1043): the
//! token from an inherited file descriptor, so it is in neither the arguments
//! nor the environment of the serve process. Unix-only (an inherited
//! descriptor has no Windows equivalent; the Windows pipe takes
//! `--token-file`, see the `windows_pipe` module).
//!
//! Split out of `transport.rs` when that file grew past its size entry (the
//! Windows pipe addition of #1051); a pure move, no behavior change. The
//! `fcntl`, `poll` and descriptor FFI keeps the transport's existing opt-in:
//! this module is named in the AGENTS.md list next to `transport.rs`.
#![allow(unsafe_code)] // SAFETY: the token-descriptor FFI (fcntl validity, isatty, poll); each unsafe block states its invariant.

use std::time::Duration;

#[cfg(unix)]
use std::io::{self, Read};

/// How long `--token-fd` waits for the writer to finish and close its end.
#[cfg(unix)]
const TOKEN_FD_WAIT: Duration = Duration::from_secs(5);

/// The bearer token from an inherited file descriptor (`--token-fd`): read to
/// the end (at most `cap` bytes), then closed. The parent writes the token into
/// a pipe and passes the read end, so the token is in neither the arguments nor
/// the environment of this process. A parent that leaves the write end open
/// gets an error after a few seconds, not a hang. Errors never carry the token.
#[cfg(unix)]
pub fn read_token_fd(fd: i32, cap: u64) -> Result<String, String> {
    read_token_fd_within(fd, cap, TOKEN_FD_WAIT)
}

#[cfg(unix)]
pub(crate) fn read_token_fd_within(fd: i32, cap: u64, wait: Duration) -> Result<String, String> {
    use std::os::fd::FromRawFd;
    if fd < 0 || fd == 1 || fd == 2 {
        return Err(format!("--token-fd {fd}: not a usable descriptor"));
    }
    if unsafe { libc::fcntl(fd, libc::F_GETFD) } == -1 {
        return Err(format!("--token-fd {fd}: not an open file descriptor"));
    }
    if unsafe { libc::isatty(fd) } == 1 {
        return Err(format!(
            "--token-fd {fd}: is a terminal; pass a pipe or file with the token"
        ));
    }
    // SAFETY: the descriptor is valid (checked above) and not standard input,
    // output or error; ownership moves here and the file closes it on drop.
    let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
    let deadline = std::time::Instant::now() + wait;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let mut p = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = left.as_millis().min(i32::MAX as u128) as i32;
        let r = unsafe { libc::poll(&mut p, 1, ms) };
        if r < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(format!(
                "--token-fd {fd}: cannot be read: {}",
                io::Error::last_os_error()
            ));
        }
        if r == 0 {
            return Err(format!(
                "--token-fd {fd}: no end of input within {} s (does the launcher close its \
                 write end after writing the token?)",
                wait.as_secs().max(1)
            ));
        }
        // Readable (data, or end of input): this read does not block.
        let n = f
            .read(&mut chunk)
            .map_err(|e| format!("--token-fd {fd}: cannot be read: {e}"))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() as u64 > cap {
            return Err(format!("--token-fd {fd}: larger than {} KiB", cap / 1024));
        }
    }
    let text =
        String::from_utf8(buf).map_err(|_| format!("--token-fd {fd}: the token is not UTF-8"))?;
    let token = text.trim();
    if token.is_empty() {
        return Err(format!("--token-fd {fd}: is empty"));
    }
    Ok(token.to_string())
}

#[cfg(not(unix))]
pub fn read_token_fd(fd: i32, _cap: u64) -> Result<String, String> {
    Err(format!(
        "--token-fd {fd}: inherited descriptors are only supported on Unix; use --token-file"
    ))
}
