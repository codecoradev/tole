//! Unit tests of `serve/missions.rs`, included by `#[path]`.

use super::*;

/// The two same-named defaults must never drift: the CLI face resolves
/// `[mission] turn_cap_trips` from the config constant (#1239), the serve
/// face's `MissionSettings::default()` from the one above.
#[test]
fn the_turn_cap_default_is_the_same_on_every_face() {
    assert_eq!(
        u64::from(DEFAULT_TURN_CAP_TRIPS),
        tole_cli::config_apply::DEFAULT_TURN_CAP_TRIPS
    );
}

use tole_core::cancel::CancelToken;

#[test]
fn shutdown_cancels_a_running_mission_and_leaves_a_finished_one_alone() {
    let m = Missions::default();
    assert_eq!(m.cancel_running(), 0, "nothing runs");
    let (running, finished) = (CancelToken::new(), CancelToken::new());
    m.plant_running("mission-a", running.clone());
    m.lock().insert(
        "mission-b".to_string(),
        Entry {
            cancel: finished.clone(),
            done: Some(Err("stopped".into())),
        },
    );
    assert_eq!(m.cancel_running(), 1);
    assert!(running.is_cancelled());
    assert!(!finished.is_cancelled());
}
