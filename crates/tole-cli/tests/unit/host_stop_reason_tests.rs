//! The stop reason of every turn outcome (a child module of `session::host`, kept in `tests/unit` for the size guard).

use super::stop_reason;
use tole_core::turn::TurnOutcome as O;

#[test]
fn maps_every_outcome_once_for_run_and_resume() {
    let s = |o: O| stop_reason(&o).unwrap();
    assert_eq!(
        s(O::Final {
            text: "t".into(),
            wrote: false
        }),
        "end_turn"
    );
    assert_eq!(s(O::BudgetExhausted), "max_tokens");
    assert_eq!(s(O::Cancelled), "cancelled");
    for o in [
        O::StopGateBlocked { reason: "r".into() },
        O::ApprovalRequired { name: "n".into() },
        O::UnknownTool { name: "n".into() },
        O::ProviderFailed {
            message: "m".into(),
        },
        O::LoopDetected {
            tool: "t".into(),
            count: 3,
        },
    ] {
        assert_eq!(s(o), "refusal");
    }
    let e = O::Storage(tole_core::storage::StorageError::Corrupt("bad".into()));
    assert_eq!(
        stop_reason(&e).unwrap_err(),
        "storage error: corrupt session file: bad"
    );
}
