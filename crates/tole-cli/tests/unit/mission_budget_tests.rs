use super::*;

#[test]
fn refusal_names_the_counter_and_the_smallest_value_that_works() {
    assert_eq!(refuse_spent((10, 160), (5, 100)), Ok(()));
    let m = refuse_spent((186, 160), (5, 100)).unwrap_err();
    assert!(
        m.starts_with("186/160 steps used; pass --max-steps >= 187"),
        "{m}"
    );
    assert!(!m.contains("tokens"), "{m}");
    // Exactly at the ceiling is spent too; both counters are named.
    let m = refuse_spent((160, 160), (100, 100)).unwrap_err();
    assert!(
        m.contains("160/160 steps used; pass --max-steps >= 161"),
        "{m}"
    );
    assert!(
        m.contains("100/100 tokens used; pass --max-tokens >= 101"),
        "{m}"
    );
}

#[test]
fn remaining_line_shows_used_max_and_left_and_never_underflows() {
    let l = remaining((26, 160), (1_200_000, 4_000_000), (3, 60));
    assert_eq!(
        l,
        "steps 26/160 (134 left); tokens 1.2M/4.0M (2.8M left); \
         time 3/60 min (57 left, this run)"
    );
    assert!(remaining((9, 5), (9, 5), (9, 5)).contains("(0 left)"));
}

#[test]
fn a_budget_exhausted_stop_names_the_poll_limit_not_a_mission_budget() {
    use tole_core::turn::TurnOutcome;
    let m = settled(&TurnOutcome::BudgetExhausted);
    assert!(m.contains("120 polls in one turn"), "{m}");
    assert!(
        m.contains("not --max-steps, --max-tokens or --max-minutes"),
        "{m}"
    );
    // Any other outcome keeps its own name.
    assert_eq!(settled(&TurnOutcome::Cancelled), "Cancelled");
}
