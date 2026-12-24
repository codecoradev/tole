//! What was typed or pasted before the plain approval prompt never answers it
//! (#1591). With the request on the screen and the question not yet, the lines
//! waiting at the terminal are dropped until none has arrived for [`QUIET`],
//! then the line typed without Enter is dropped too. Only then is the question
//! printed. End of input (Ctrl+D) and input that never ends deny.

use std::io::{ErrorKind, Read};
use std::time::{Duration, Instant};

/// Time without a new line before the question is asked, as in the TUI (#1542).
const QUIET: Duration = Duration::from_millis(400);
/// Input that is still arriving after this long is a denial.
const LIMIT: Duration = Duration::from_secs(3);

/// The terminal at stdin. `lines` reads what waits without blocking: the
/// controlling terminal opened a second time, so stdin's own flags do not change.
pub(crate) struct Terminal {
    lines: Option<std::fs::File>,
}

impl Terminal {
    /// `None` when stdin is no terminal: piped input is never touched.
    pub(crate) fn at_stdin() -> Option<Self> {
        let tty = std::io::IsTerminal::is_terminal(&std::io::stdin());
        tty.then(|| Self { lines: open() })
    }

    /// Whether "always" may be offered. Not when the waiting lines cannot be
    /// read; on Windows nothing is ever dropped, and the offer stays.
    pub(crate) fn may_offer(&self) -> bool {
        self.lines.is_some() || cfg!(not(unix))
    }

    /// The number of lines dropped, or why the call is denied.
    pub(crate) fn settle(self) -> Result<usize, &'static str> {
        if cfg!(not(unix)) {
            return Ok(0);
        }
        let dropped = match self.lines {
            Some(tty) => drain(tty, QUIET, LIMIT)?,
            None => {
                std::thread::sleep(QUIET);
                0
            }
        };
        if !flush() {
            return Err("the terminal could not be cleared of earlier input");
        }
        Ok(dropped)
    }
}

/// Reads line by line until none came for `quiet`; the number of lines read.
fn drain(mut from: impl Read, quiet: Duration, limit: Duration) -> Result<usize, &'static str> {
    let mut buf = [0u8; 4096];
    let (start, mut last, mut lines) = (Instant::now(), Instant::now(), 0);
    while start.elapsed() < limit {
        match from.read(&mut buf) {
            Ok(0) => return Err("end of input (Ctrl+D) before the question"),
            Ok(_) => (last, lines) = (Instant::now(), lines + 1),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if last.elapsed() >= quiet {
                    return Ok(lines);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return Err("the terminal could not be read"),
        }
    }
    Err("input kept arriving before the question")
}

#[cfg(unix)]
fn open() -> Option<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open("/dev/tty")
        .ok()
}

/// Drops everything stdin's terminal holds, an unfinished line included.
#[cfg(unix)]
#[allow(unsafe_code)] // SAFETY: tcflush on descriptor 0 takes no pointer; a bad descriptor is an error.
fn flush() -> bool {
    loop {
        // SAFETY: see above.
        if unsafe { libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH) } == 0 {
            return true;
        }
        if std::io::Error::last_os_error().kind() != ErrorKind::Interrupted {
            return false;
        }
    }
}

/// No such calls in std here: typed-ahead input stays.
#[cfg(not(unix))]
fn open() -> Option<std::fs::File> {
    None
}

#[cfg(not(unix))]
fn flush() -> bool {
    true
}

#[cfg(test)]
#[path = "../tests/unit/typed_ahead_tests.rs"]
mod tests;
