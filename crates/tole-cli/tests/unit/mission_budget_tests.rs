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

#[test]
fn a_plus_prefix_is_an_increment_and_anything_else_is_refused() {
    let f = |s: &str| s.parse::<Flag>();
    assert_eq!(
        f("160"),
        Ok(Flag {
            value: 160,
            extend: false
        })
    );
    assert_eq!(
        f("+40"),
        Ok(Flag {
            value: 40,
            extend: true
        })
    );
    assert_eq!(
        f("+0"),
        Ok(Flag {
            value: 0,
            extend: true
        })
    );
    for bad in ["", "+", "++5", "+-5", "-5", "1e3", "+ 5", "5k", " 5"] {
        assert!(f(bad).is_err(), "{bad:?} must be refused");
    }
    assert!(f("99999999999999999999999")
        .unwrap_err()
        .contains("too large"));
}

#[test]
fn extend_adds_the_increment_to_what_was_used_and_leaves_the_rest() {
    let used = (186, 6_900_000);
    let both = Extend::of("+100".parse().ok(), "+1000".parse().ok());
    assert_eq!(both.apply(used, (100, 1000)), (286, 6_901_000));
    let steps_only = Extend::of("+5".parse().ok(), "8000000".parse().ok());
    assert_eq!(steps_only.apply(used, (5, 8_000_000)), (191, 8_000_000));
    assert_eq!(Extend::default().apply(used, (160, 4)), (160, 4));
    assert_eq!(both.apply((u64::MAX, 0), (5, 5)).0, u64::MAX, "saturates");
}
