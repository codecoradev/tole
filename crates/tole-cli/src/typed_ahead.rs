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
    // Without line mode one read takes several lines, and those an earlier read
    // left in the buffer of `input` can be neither seen nor dropped here.
    if !line_mode() {
        return Err("the terminal is not in line mode (stty icanon)");
    }
    let (start, mut dropped) = (Instant::now(), 0);
    loop {
        dropped += drain(|| next(input), QUIET, || start.elapsed() >= LIMIT)?;
        if !flush() {
            return Err("the terminal could not be cleared of earlier input");
        }
        // The flush drops what the kernel's line buffer holds (4 KiB on Linux).
        // Input that came in just before it may be longer: then once more.
        match ready() {
            Some(false) => return Ok(dropped),
            Some(true) => {}
            None => return Err("the terminal could not be read"),
        }
    }
}

/// Takes lines until none came for `quiet`; the number of lines taken. A line
/// that comes when it is `late` denies.
fn drain(
    mut next: impl FnMut() -> Next,
    quiet: Duration,
    late: impl Fn() -> bool,
) -> Result<usize, &'static str> {
    let (mut last, mut lines) = (Instant::now(), 0);
    loop {
        // Taken before the look: a stall after it must not count as quiet.
        let was_quiet = last.elapsed() >= quiet;
        match next() {
            Next::Line if late() => return Err("input kept arriving before the question"),
            Next::Line => (last, lines) = (Instant::now(), lines + 1),
            Next::Nothing if was_quiet => return Ok(lines),
            Next::Nothing => {}
            Next::End => return Err("end of input (Ctrl+D) before the question"),
            Next::Failed => return Err("the terminal could not be read"),
        }
    }
}

/// Takes the next line at stdin. In line mode a terminal is readable only once
/// a whole line (or an end of input) waits, so the read does not block.
fn next(input: &mut impl BufRead) -> Next {
    match ready() {
        Some(true) => {}
        Some(false) => return Next::Nothing,
        None => return Next::Failed,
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

/// Whether stdin is readable within 10 ms; `None` when that cannot be asked.
/// `select`, since `poll` refuses `/dev/tty` on macOS.
#[allow(unsafe_code)] // SAFETY: plain C structs, valid for the call; descriptor 0 fits an fd_set.
fn ready() -> Option<bool> {
    let mut wait = libc::timeval {
        tv_sec: 0,
        tv_usec: 10_000,
    };
    let none = std::ptr::null_mut();
    // SAFETY: see above; an all-zero fd_set is the empty set.
    let n = unsafe {
        let mut set: libc::fd_set = std::mem::zeroed();
        libc::FD_SET(libc::STDIN_FILENO, &mut set);
        libc::select(libc::STDIN_FILENO + 1, &mut set, none, none, &mut wait)
    };
    match n {
        -1 if interrupted() => Some(false),
        -1 => None,
        n => Some(n > 0),
    }
}

/// Whether stdin's terminal hands out whole lines, one a read.
#[allow(unsafe_code)] // SAFETY: tcgetattr fills one valid termios; all-zero is a valid one.
fn line_mode() -> bool {
    // SAFETY: see above.
    unsafe {
        let mut mode: libc::termios = std::mem::zeroed();
        libc::tcgetattr(libc::STDIN_FILENO, &mut mode) == 0 && mode.c_lflag & libc::ICANON != 0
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
