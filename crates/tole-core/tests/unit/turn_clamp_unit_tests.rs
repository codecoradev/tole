//! The per-turn step cap a host clamps (#1239, AC3).

use super::{clamp_turn_steps, turn_step_cap, MAX_STEPS};

#[test]
fn without_a_clamp_the_cap_is_max_steps() {
    assert_eq!(turn_step_cap(), MAX_STEPS);
}

#[test]
fn a_clamp_holds_until_its_guard_drops() {
    let guard = clamp_turn_steps(10);
    assert_eq!(turn_step_cap(), 10);
    drop(guard);
    assert_eq!(turn_step_cap(), MAX_STEPS);
}

#[test]
fn a_clamp_out_of_range_is_ignored() {
    for cap in [0, MAX_STEPS, MAX_STEPS + 1, usize::MAX] {
        let _guard = clamp_turn_steps(cap);
        assert_eq!(turn_step_cap(), MAX_STEPS, "cap {cap}");
    }
}
