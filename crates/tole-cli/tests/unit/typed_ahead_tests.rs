//! Unit tests of `typed_ahead::drain` (#1516, #1591): what waits at the
//! terminal must never answer an approval prompt.

use super::{drain, Next};
use std::time::{Duration, Instant};

const QUIET: Duration = Duration::from_millis(100);

fn never() -> bool {
    false
}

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
        assert_eq!(drain(lines(vec![0; n]), QUIET, never), Ok(n), "{n}");
    }
}

#[test]
fn a_line_inside_the_quiet_time_starts_it_again() {
    let start = Instant::now();
    let dropped = drain(lines(vec![0, 50]), Duration::from_secs(1), never);
    assert_eq!(dropped, Ok(2));
    assert!(start.elapsed() >= Duration::from_millis(1050), "waited");
}

#[test]
fn input_that_never_ends_denies() {
    let why = drain(|| Next::Line, QUIET, || true).unwrap_err();
    assert!(why.contains("kept arriving"), "{why}");
}

/// A stop (Ctrl+Z) past the limit is no input, and no quiet time either: a
/// line that waits after it is still dropped.
#[test]
fn a_stall_is_neither_input_nor_quiet() {
    let mut looks = 0;
    let stalled = || {
        looks += 1;
        match looks {
            1 => {
                std::thread::sleep(QUIET * 2);
                Next::Nothing
            }
            2 => Next::Line,
            _ => {
                std::thread::sleep(Duration::from_millis(1));
                Next::Nothing
            }
        }
    };
    assert_eq!(drain(stalled, QUIET, never), Ok(1));
    let slow = || {
        std::thread::sleep(QUIET);
        Next::Nothing
    };
    assert_eq!(drain(slow, QUIET, || true), Ok(0));
}

#[test]
fn end_of_input_and_a_failed_read_deny() {
    let why = drain(|| Next::End, QUIET, never).unwrap_err();
    assert!(why.contains("end of input"), "{why}");
    let why = drain(|| Next::Failed, QUIET, never).unwrap_err();
    assert!(why.contains("could not be read"), "{why}");
}
