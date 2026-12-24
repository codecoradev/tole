//! Unit tests of `stdio_prompt::drain` (#1516): what waits at the terminal must
//! never answer a prompt that offers "always".

use super::drain;
use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Read};

/// A terminal: one line per read, then `WouldBlock`. `None` is an interrupt.
struct Tty(VecDeque<Option<&'static [u8]>>);

impl Read for Tty {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.0.pop_front() {
            Some(Some(line)) => {
                buf[..line.len()].copy_from_slice(line);
                Ok(line.len())
            }
            Some(None) => Err(ErrorKind::Interrupted.into()),
            None => Err(Error::from(ErrorKind::WouldBlock)),
        }
    }
}

fn lines(n: usize) -> Tty {
    Tty(std::iter::repeat_n(Some(&b"a\n"[..]), n).collect())
}

#[test]
fn waiting_lines_are_dropped_and_the_prompt_goes_on() {
    for n in [0, 1, 200] {
        let mut tty = lines(n);
        assert!(drain(&mut tty), "{n}");
        assert!(tty.0.is_empty(), "{n} lines: some are left");
    }
}

#[test]
fn more_lines_than_the_bound_deny_instead_of_answering() {
    let mut tty = lines(600);
    assert!(!drain(&mut tty));
    assert!(!tty.0.is_empty(), "the case has lines left over");
}

#[test]
fn an_interrupt_does_not_end_the_drain_early() {
    let mut tty = Tty(VecDeque::from([None, Some(&b"a\n"[..])]));
    assert!(drain(&mut tty));
    assert!(tty.0.is_empty());
}

#[test]
fn end_of_file_denies() {
    assert!(!drain(std::io::empty()));
}
