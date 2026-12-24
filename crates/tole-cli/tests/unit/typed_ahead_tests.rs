//! Unit tests of `typed_ahead::drain` (#1516, #1591): what waits at the
//! terminal must never answer an approval prompt.

use super::drain;
use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Read};
use std::time::{Duration, Instant};

const QUIET: Duration = Duration::from_millis(100);
const LIMIT: Duration = Duration::from_secs(20);

/// A terminal: one line per read, each from its time on, then `WouldBlock`.
/// `None` is an interrupt.
struct Tty(Instant, VecDeque<(u64, Option<&'static [u8]>)>);

impl Read for Tty {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.1.front() {
            Some((at, _)) if self.0.elapsed() >= Duration::from_millis(*at) => {}
            _ => return Err(Error::from(ErrorKind::WouldBlock)),
        }
        let line = self.1.pop_front().and_then(|(_, l)| l);
        let line = line.ok_or(Error::from(ErrorKind::Interrupted))?;
        buf[..line.len()].copy_from_slice(line);
        Ok(line.len())
    }
}

fn tty(lines: impl IntoIterator<Item = (u64, Option<&'static [u8]>)>) -> Tty {
    Tty(Instant::now(), lines.into_iter().collect())
}

#[test]
fn waiting_lines_are_dropped_and_the_prompt_goes_on() {
    for n in [0, 1, 200, 5000] {
        let mut t = tty((0..n).map(|_| (0, Some(&b"y\n"[..]))));
        assert_eq!(drain(&mut t, QUIET, LIMIT), Ok(n), "{n}");
        assert!(t.1.is_empty(), "{n} lines: some are left");
    }
}

#[test]
fn a_line_inside_the_quiet_time_starts_it_again() {
    let mut t = tty([(0, Some(&b"y\n"[..])), (50, Some(&b"y\n"[..]))]);
    assert_eq!(drain(&mut t, Duration::from_secs(1), LIMIT), Ok(2));
    assert!(t.0.elapsed() >= Duration::from_millis(1050), "waited again");
}

#[test]
fn input_that_never_ends_denies() {
    let why = drain(std::io::repeat(b'y'), QUIET, Duration::from_millis(200)).unwrap_err();
    assert!(why.contains("kept arriving"), "{why}");
}

#[test]
fn an_interrupt_does_not_end_the_drain_early() {
    let mut t = tty([(0, None), (0, Some(&b"y\n"[..]))]);
    assert_eq!(drain(&mut t, QUIET, LIMIT), Ok(1));
}

#[test]
fn end_of_file_and_a_read_error_deny() {
    let why = drain(std::io::empty(), QUIET, LIMIT).unwrap_err();
    assert!(why.contains("end of input"), "{why}");
    struct Gone;
    impl Read for Gone {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(Error::other("hung up"))
        }
    }
    assert!(drain(Gone, QUIET, LIMIT).is_err());
}
