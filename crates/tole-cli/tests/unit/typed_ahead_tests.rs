//! Unit tests of `typed_ahead::drain` (#1516, #1591): what waits at the
//! terminal must never answer an approval prompt.

use super::{drain, Next};
use std::time::{Duration, Instant};

const QUIET: Duration = Duration::from_millis(100);
const LIMIT: Duration = Duration::from_secs(20);

/// A terminal at which one line arrives at each of these times (ms).
fn lines(at: Vec<u64>) -> impl FnMut() -> Next {
    let (start, mut at) = (Instant::now(), at.into_iter().peekable());
    move || {
        let due = |ms: &u64| start.elapsed() >= Duration::from_millis(*ms);
        if at.next_if(due).is_some() {
            return Next::Line;
        }
        std::thread::sleep(Duration::from_millis(1));
        Next::Nothing
    }
}

#[test]
fn waiting_lines_are_dropped_and_the_prompt_goes_on() {
    for n in [0, 1, 200, 5000] {
        assert_eq!(drain(lines(vec![0; n]), QUIET, LIMIT), Ok(n), "{n}");
    }
}

#[test]
fn a_line_inside_the_quiet_time_starts_it_again() {
    let start = Instant::now();
    let dropped = drain(lines(vec![0, 50]), Duration::from_secs(1), LIMIT);
    assert_eq!(dropped, Ok(2));
    assert!(start.elapsed() >= Duration::from_millis(1050), "waited");
}

#[test]
fn input_that_never_ends_denies() {
    let why = drain(|| Next::Line, QUIET, Duration::from_millis(200)).unwrap_err();
    assert!(why.contains("kept arriving"), "{why}");
}

/// A stop (Ctrl+Z) longer than the limit is no input.
#[test]
fn time_without_input_never_denies() {
    let mut first = true;
    let stopped = || {
        if std::mem::take(&mut first) {
            std::thread::sleep(Duration::from_millis(100));
        }
        Next::Nothing
    };
    assert_eq!(drain(stopped, QUIET, Duration::from_millis(20)), Ok(0));
}

#[test]
fn end_of_input_and_a_failed_read_deny() {
    let why = drain(|| Next::End, QUIET, LIMIT).unwrap_err();
    assert!(why.contains("end of input"), "{why}");
    let why = drain(|| Next::Failed, QUIET, LIMIT).unwrap_err();
    assert!(why.contains("could not be read"), "{why}");
}
