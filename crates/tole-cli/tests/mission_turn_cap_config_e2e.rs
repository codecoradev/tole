//! #1239 `mission.turn_cap_trips` (the owner's patience for capped turns):
//! the configured values, split out of `mission_turn_cap_e2e.rs` to keep that
//! file under the size cap. The loop behavior lives there; this file covers a
//! patience of 1, the unset default, and the refused values (0, above
//! `u32::MAX`).

mod mission_harness;
use mission_harness::*;
use std::process::Stdio;

/// AC2 with `mission.turn_cap_trips = 1`: the FIRST capped turn ends the
/// mission as `exhausted_turn_cap` — the owner's patience is one turn.
#[test]
fn a_turn_cap_trips_of_one_stops_after_the_first_capped_turn() {
    let dir = TestDir::new("tole-mission-cap-trips1");
    let r = run_in_cfg(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "200"],
        None,
        Some(1),
    );
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 1, "{}", r.out);
    assert_eq!(r.count("steps:"), TURN_CAP as u64, "{}", r.out);
    assert!(r.err.contains("32-step cap (1/1)"), "{}", r.err);
}

/// AC2 default: without the key the patience is exactly what it always was
/// (`DEFAULT_TURN_CAP_TRIPS` capped turns, `(3/3)` on stderr).
#[test]
fn the_unset_key_keeps_the_default_patience_of_three() {
    let dir = TestDir::new("tole-mission-cap-trips-default");
    let r = run_in_cfg(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "500"],
        None,
        None,
    );
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
    assert!(r.err.contains("32-step cap (3/3)"), "{}", r.err);
}

/// `turn_cap_trips = 0` is refused: a mission that tolerates nothing would
/// stop before its first turn.
#[test]
fn a_turn_cap_trips_of_zero_is_refused() {
    let dir = TestDir::new("tole-mission-cap-trips0");
    let mut cmd = common::hermetic_command(
        env!("CARGO_BIN_EXE_tole"),
        &dir.join("home"),
        &[
            ("TOLE_BASE_URL", "http://127.0.0.1:1/v1"),
            ("TOLE_MODEL", "mock-model"),
            ("TOLE_API_KEY", "sk-test"),
        ],
    );
    let cfg = dir.join("home").join("tole");
    std::fs::create_dir_all(&cfg).unwrap();
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(cfg.join("config.toml"), "[mission]\nturn_cap_trips = 0\n").unwrap();
    cmd.args([
        "mission",
        "-s",
        dir.join("sessions").to_str().unwrap(),
        "--yes",
    ])
    .arg("write the change")
    .current_dir(&work)
    .stdin(Stdio::null());
    let o = cmd.output().expect("run tole");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{}", err);
    assert!(err.contains("mission.turn_cap_trips"), "{}", err);
}

/// A value above u32::MAX is refused at validation (the loop stores the trip
/// count as u32; 2^32 would truncate to 0 after validation otherwise).
#[test]
fn a_turn_cap_trips_above_u32_is_refused() {
    let dir = TestDir::new("tole-mission-cap-trips-u32");
    let mut cmd = common::hermetic_command(
        env!("CARGO_BIN_EXE_tole"),
        &dir.join("home"),
        &[
            ("TOLE_BASE_URL", "http://127.0.0.1:1/v1"),
            ("TOLE_MODEL", "mock-model"),
            ("TOLE_API_KEY", "sk-test"),
        ],
    );
    let cfg = dir.join("home").join("tole");
    std::fs::create_dir_all(&cfg).unwrap();
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(
        cfg.join("config.toml"),
        format!("[mission]\nturn_cap_trips = {}\n", u64::from(u32::MAX) + 1),
    )
    .unwrap();
    cmd.args([
        "mission",
        "-s",
        dir.join("sessions").to_str().unwrap(),
        "--yes",
    ])
    .arg("write the change")
    .current_dir(&work)
    .stdin(Stdio::null());
    let o = cmd.output().expect("run tole");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{}", err);
    assert!(err.contains("at most"), "{}", err);
}
