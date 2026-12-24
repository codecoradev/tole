//! What was typed or pasted before the plain approval prompt never answers it
//! (#1591). With the request on the screen and the question not yet, the lines
//! waiting at the terminal are read away until none has arrived for [`QUIET`],
//! then the line typed without Enter is dropped too. Only then is the question
//! printed. End of input (Ctrl+D) and input that never ends deny.

use std::io::BufRead;
use std::time::{Duration, Instant};

/// Time without a new line before the question is asked, as in the TUI (#1542).
const QUIET: Duration = Duration::from_millis(400);
/// A line that arrives this long after the request is a denial.
const LIMIT: Duration = Duration::from_secs(3);

/// What the terminal had within a moment.
enum Next {
    Line,
    Nothing,
    End,
    Failed,
}

/// Clears the terminal at stdin, which `input` reads and the caller holds
/// locked: the number of lines dropped, or why the call is denied.
pub(crate) fn settle(input: &mut impl BufRead) -> Result<usize, &'static str> {
    let dropped = drain(|| next(input), QUIET, LIMIT)?;
    if !flush() {
        return Err("the terminal could not be cleared of earlier input");
    }
    Ok(dropped)
}

/// Takes lines until none came for `quiet`; the number of lines taken.
fn drain(
    mut next: impl FnMut() -> Next,
    quiet: Duration,
    limit: Duration,
) -> Result<usize, &'static str> {
    let (start, mut last, mut lines) = (Instant::now(), Instant::now(), 0);
    loop {
        match next() {
            Next::Line if start.elapsed() >= limit => {
                return Err("input kept arriving before the question")
            }
            Next::Line => (last, lines) = (Instant::now(), lines + 1),
            Next::Nothing if last.elapsed() >= quiet => return Ok(lines),
            Next::Nothing => {}
            Next::End => return Err("end of input (Ctrl+D) before the question"),
            Next::Failed => return Err("the terminal could not be read"),
        }
    }
}

/// Waits up to 10 ms for a line at stdin and takes it. A terminal is readable
/// only once a whole line (or an end of input) waits, so the read never blocks.
#[allow(unsafe_code)] // SAFETY: poll gets one valid pollfd that outlives the call.
fn next(input: &mut impl BufRead) -> Next {
    let mut stdin = libc::pollfd {
        fd: libc::STDIN_FILENO,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: see above.
    match unsafe { libc::poll(&mut stdin, 1, 10) } {
        0 => return Next::Nothing,
        -1 if interrupted() => return Next::Nothing,
        -1 => return Next::Failed,
        _ if stdin.revents & libc::POLLNVAL != 0 => return Next::Failed,
        _ => {}
    }
    let read = input.fill_buf().map(<[u8]>::len);
    input.consume(*read.as_ref().unwrap_or(&0));
    match read {
        Ok(0) => Next::End,
        Ok(_) => Next::Line,
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Next::Nothing,
        Err(_) => Next::Failed,
    }
}

/// Drops everything stdin's terminal holds, an unfinished line included.
#[allow(unsafe_code)] // SAFETY: tcflush takes no pointer; a bad descriptor is an error.
fn flush() -> bool {
    loop {
        // SAFETY: see above.
        if unsafe { libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH) } == 0 {
            return true;
        }
        if !interrupted() {
            return false;
        }
    }
}

fn interrupted() -> bool {
    std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
}

#[cfg(test)]
#[path = "../tests/unit/typed_ahead_tests.rs"]
mod tests;
