//! The pure parts of the graceful shutdown (#1014): the grace period's sources,
//! how a drain ends and what the error names (moved out of
//! `src/serve_support/shutdown.rs` so the crate's source only goes down, #1251).

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use tole_cli::serve_support::shutdown::{
    grace, sleep_unless, Countdown, Ending, DEFAULT_GRACE_SECS, GRACE_ENV, MAX_GRACE_SECS,
};

#[test]
fn the_grace_comes_from_the_flag_then_the_environment_then_the_default() {
    let secs = |f, e: Option<&str>| grace(f, e.map(String::from)).map(|d| d.as_secs());
    assert_eq!(secs(None, None), Ok(DEFAULT_GRACE_SECS));
    assert_eq!(secs(None, Some("7")), Ok(7));
    assert_eq!(secs(None, Some(" 7 ")), Ok(7));
    assert_eq!(secs(None, Some("  ")), Ok(DEFAULT_GRACE_SECS));
    assert_eq!(secs(Some(3), Some("7")), Ok(3), "the flag wins");
    assert_eq!(secs(Some(0), None), Ok(0), "zero means do not wait");
}

#[test]
fn a_bad_grace_is_refused_by_name() {
    let e = grace(None, Some("soon".into())).unwrap_err();
    assert!(e.contains(GRACE_ENV), "{e}");
    let e = grace(Some(MAX_GRACE_SECS + 1), None).unwrap_err();
    assert!(e.contains("at most"), "{e}");
    assert!(grace(None, Some("-1".into())).is_err());
}

#[test]
fn a_drain_ends_clean_when_done_and_on_the_clock_otherwise() {
    let c = Countdown::start(Duration::from_secs(3600));
    assert_eq!(c.check(false), None);
    assert_eq!(c.check(true), Some(Ending::Clean));
    let c = Countdown::start(Duration::ZERO);
    assert_eq!(c.check(false), Some(Ending::GraceExpired));
    assert_eq!(c.check(true), Some(Ending::Clean), "done beats the clock");
}

#[test]
fn only_an_unclean_end_is_an_error_and_it_names_what_was_left() {
    let g = Duration::from_secs(20);
    assert!(Ending::Clean
        .into_result("tole serve", g, || unreachable!())
        .is_ok());
    let e = Ending::GraceExpired
        .into_result("tole serve", g, || "2 turn(s)".into())
        .unwrap_err()
        .to_string();
    assert!(e.contains("20s") && e.contains("2 turn(s)"), "{e}");
    let e = Ending::SecondSignal
        .into_result("tole serve", g, || "1 turn(s)".into())
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("second signal") && e.contains("1 turn(s)"),
        "{e}"
    );
}

#[test]
fn a_sleep_returns_as_soon_as_the_stop_flag_is_set() {
    let stop = AtomicBool::new(true);
    let started = Instant::now();
    sleep_unless(&stop, Duration::from_secs(30));
    assert!(started.elapsed() < Duration::from_secs(5));
    let stop = AtomicBool::new(false);
    let started = Instant::now();
    sleep_unless(&stop, Duration::from_millis(120));
    assert!(started.elapsed() >= Duration::from_millis(100));
}
