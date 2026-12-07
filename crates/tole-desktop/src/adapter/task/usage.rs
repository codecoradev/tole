//! A `GET /sessions/{id}/status` answer as the side panel's Usage tab.
//!
//! The serve's status carries the session's usage report (`usage_report`, which
//! the typed client keeps as an opaque value: token counters and, per turn, the
//! cost the provider reported) and the model's context window with the tokens
//! of the last prompt (`contextWindow`, `contextUsed`). Every figure is read
//! with `get` and `as_*`: a missing or mistyped one is unknown (`None`), never
//! zero, and the scan of the per-turn list is bounded.
//!
//! - **Not read** (`None` for the whole answer): the report is `null`, which is
//!   what the serve answers while a turn holds the session, or is not an object.
//! - **Tokens**: unknown when the session has no step that reported usage
//!   (`steps` is 0 or missing): a session recorded before the ledger existed
//!   reads 0 too, and a zero would be a guess.
//! - **Context**: the last prompt's tokens over the window, in permille, only
//!   when both are known and the tokens are above zero (the serve answers 0 for
//!   a session with no prompt measured yet).
//! - **Cost**: the sum of the turns' `cost_usd`, in millionths of a dollar, and
//!   only when every turn carries one and the list was read whole. A turn with
//!   no cost (or a mistyped or negative one) or a list cut at the bound makes
//!   the total unknown: a sum of some turns is not the session's cost.

use serde_json::Value;
use tole_client::SessionStatus;
use tole_desktop_model::task::PanelUsage;

/// The most turns of the report's list read for the cost.
const MAX_TURNS: usize = 10_000;

fn count(report: &Value, key: &str) -> Option<u64> {
    report.get(key)?.as_u64()
}

/// The cost of the report's turns, in millionths of a dollar: the whole
/// session's or nothing. A turn that tells no cost, a list that is empty or cut
/// at [`MAX_TURNS`] leave it unknown.
fn cost_micros(report: &Value) -> Option<u64> {
    let turns = report.get("turns")?.as_array()?;
    if turns.is_empty() || turns.len() > MAX_TURNS {
        return None;
    }
    let mut sum = 0.0_f64;
    for turn in turns {
        let cost = turn.get("cost_usd").and_then(Value::as_f64)?;
        if !cost.is_finite() || cost < 0.0 {
            return None;
        }
        sum += cost;
    }
    // A float that does not fit saturates; no session costs a trillion dollars.
    Some((sum * 1e6).round().min(1e18) as u64)
}

/// The context fullness in permille, `None` unless it can be told.
fn context_permille(window: Option<u64>, used: Option<u64>) -> Option<u16> {
    let (window, used) = (window.filter(|w| *w > 0)?, used.filter(|u| *u > 0)?);
    let permille = u128::from(used.min(window)) * 1_000 / u128::from(window);
    u16::try_from(permille).ok()
}

/// The usage `status` tells, or `None` when it tells none (see the module docs).
pub fn panel_usage(status: &SessionStatus) -> Option<PanelUsage> {
    let report = &status.usage_report;
    if !report.is_object() {
        return None;
    }
    let reported = count(report, "steps").is_some_and(|steps| steps > 0);
    let tokens = |key| count(report, key).filter(|_| reported);
    Some(PanelUsage {
        prompt_tokens: tokens("prompt_tokens"),
        completion_tokens: tokens("completion_tokens"),
        context_permille: context_permille(status.context_window, status.context_used),
        cost_micros: cost_micros(report),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn status(report: Value, window: Option<u64>, used: Option<u64>) -> SessionStatus {
        serde_json::from_value(json!({
            "id": "s1", "entries": null, "busy": false, "usage_report": report,
            "model": null, "effort": null, "contextWindow": window,
            "contextUsed": used, "name": null, "snapshotAt": null, "stale": false,
        }))
        .expect("a status")
    }

    #[test]
    fn a_report_is_the_tokens_the_context_and_the_cost_of_the_session() {
        let report = json!({
            "steps": 3, "prompt_tokens": 41_250, "completion_tokens": 3_104,
            "turns": [
                {"turn": 1, "cost_usd": 0.0100},
                {"turn": 2, "cost_usd": 0.0},
                {"turn": 3, "cost_usd": 0.002345},
            ],
        });
        let got = panel_usage(&status(report, Some(100_000), Some(48_000))).expect("usage");
        assert_eq!(got.prompt_tokens, Some(41_250));
        assert_eq!(got.completion_tokens, Some(3_104));
        assert_eq!(got.context_permille, Some(480));
        assert_eq!(got.cost_micros, Some(12_345));
    }

    #[test]
    fn a_status_with_no_report_is_not_read_and_never_zero() {
        for report in [Value::Null, json!("x"), json!([1, 2]), json!(7)] {
            assert_eq!(panel_usage(&status(report, Some(10), Some(5))), None);
        }
    }

    #[test]
    fn a_session_with_no_step_that_reported_usage_has_unknown_tokens() {
        for report in [
            json!({"steps": 0, "prompt_tokens": 0, "completion_tokens": 0}),
            json!({"prompt_tokens": 5, "completion_tokens": 5}),
            json!({"steps": "3", "prompt_tokens": 5}),
        ] {
            let got = panel_usage(&status(report, None, None)).expect("an object is read");
            assert_eq!(got, PanelUsage::default(), "unknown, not a measured zero");
        }
    }

    #[test]
    fn mistyped_and_hostile_figures_are_unknown_and_never_panic() {
        let report = json!({
            "steps": 2, "prompt_tokens": -5, "completion_tokens": 1.5,
            "turns": [{"cost_usd": "free"}, {"cost_usd": -1.0}, "x", null],
        });
        let got = panel_usage(&status(report, Some(0), Some(u64::MAX))).expect("usage");
        assert_eq!((got.prompt_tokens, got.completion_tokens), (None, None));
        assert_eq!(got.context_permille, None, "a zero window tells nothing");
        assert_eq!(got.cost_micros, None, "mistyped turns make no total");
        let big = json!({"steps": 1, "turns": [{"cost_usd": 1e300}]});
        assert_eq!(
            panel_usage(&status(big, None, None)).unwrap().cost_micros,
            Some(1_000_000_000_000_000_000),
            "saturates"
        );
        let huge = json!({"steps": u64::MAX, "prompt_tokens": u64::MAX, "completion_tokens": 0});
        let got = panel_usage(&status(huge, Some(u64::MAX), Some(u64::MAX))).expect("usage");
        assert_eq!(got.prompt_tokens, Some(u64::MAX));
        assert_eq!(got.context_permille, Some(1_000));
    }

    #[test]
    fn the_context_needs_a_window_and_a_measured_prompt_and_stops_at_full() {
        let report = || json!({"steps": 1, "prompt_tokens": 1, "completion_tokens": 1});
        let permille = |w, u| {
            panel_usage(&status(report(), w, u))
                .unwrap()
                .context_permille
        };
        assert_eq!(permille(Some(1_000), Some(481)), Some(481));
        assert_eq!(
            permille(Some(1_000), Some(5_000)),
            Some(1_000),
            "over is full"
        );
        assert_eq!(permille(None, Some(5)), None);
        assert_eq!(permille(Some(1_000), None), None);
        assert_eq!(
            permille(Some(1_000), Some(0)),
            None,
            "0 is what an unmeasured session reads"
        );
    }

    #[test]
    fn the_cost_is_the_whole_sessions_or_unknown_never_a_sum_of_some_turns() {
        let cost = |turns: Value| {
            let report = json!({"steps": 1, "turns": turns});
            panel_usage(&status(report, None, None))
                .unwrap()
                .cost_micros
        };
        assert_eq!(cost(json!([{"cost_usd": null}, {}])), None, "none reports");
        assert_eq!(cost(json!([])), None, "no turn, no total");
        assert_eq!(
            cost(json!([{"cost_usd": 1.0}, {"cost_usd": null}])),
            None,
            "one turn without a cost: the total would be a guess"
        );
        assert_eq!(cost(json!([{"cost_usd": 1.0}, {"cost_usd": -1.0}])), None);
        assert_eq!(
            cost(json!([{"cost_usd": 1.0}, {"cost_usd": 0.5}])),
            Some(1_500_000)
        );
        let mut turns = vec![json!({"cost_usd": 0.0}); MAX_TURNS];
        assert_eq!(cost(Value::Array(turns.clone())), Some(0), "at the bound");
        turns.push(json!({"cost_usd": 5.0}));
        assert_eq!(
            cost(Value::Array(turns)),
            None,
            "a list cut at the bound is not the whole session"
        );
    }
}
