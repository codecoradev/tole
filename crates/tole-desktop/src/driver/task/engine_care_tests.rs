//! The care a task is drawn with is the one the serve states in a status
//! answer: never a guess, and "not known" for a serve that says none or a word
//! this window does not know.

use serde_json::json;
use tole_client::SessionStatus;
use tole_desktop_model::task::TaskCare;

use super::calls::{Call, Lane, Reply};
use super::fixtures::finished;
use super::sim::Sim;

fn stated(word: Option<&str>) -> SessionStatus {
    let mut v = json!({"id": "s-1", "entries": null, "busy": false, "usage_report": null,
        "model": null, "effort": null, "contextWindow": null, "contextUsed": null,
        "name": null, "snapshotAt": null, "stale": false});
    if let Some(w) = word {
        v["care"] = json!(w);
    }
    serde_json::from_value(v).unwrap()
}

/// A task whose turn ended, then one status read answered with `status`.
fn after_status(look_only: bool, status: SessionStatus) -> Sim {
    let mut sim = if look_only {
        Sim::live_look_only()
    } else {
        Sim::live()
    };
    sim.manual_usage = true;
    sim.prompt("tidy");
    sim.answer_prompt(Ok(finished()));
    sim.advance(300);
    let token = match sim.take(Lane::Status) {
        Call::Usage { token } => token,
        _ => panic!("not a usage call"),
    };
    sim.answer(Reply::Usage(token, Ok(status)));
    sim
}

#[test]
fn the_task_is_drawn_with_the_level_the_serve_states() {
    let level = |word| after_status(false, stated(Some(word))).view().status.care;
    assert_eq!(level("configured"), Some(TaskCare::Configured));
    assert_eq!(level("ask_first"), Some(TaskCare::AskFirst));
    assert_eq!(level("look_only"), Some(TaskCare::LookOnly));
}

#[test]
fn a_serve_that_states_none_or_an_unknown_word_leaves_the_care_not_known() {
    for word in [None, Some(""), Some("allow_all"), Some("ASK_FIRST")] {
        let sim = after_status(false, stated(word));
        assert_eq!(sim.view().status.care, None, "{word:?}");
    }
    // Before any status was read nothing is stated either.
    assert_eq!(Sim::live().view().status.care, None);
}

#[test]
fn a_plan_mode_task_says_look_only_even_when_the_serve_states_nothing() {
    assert_eq!(
        Sim::live_look_only().view().status.care,
        Some(TaskCare::LookOnly)
    );
    let sim = after_status(true, stated(None));
    assert_eq!(sim.view().status.care, Some(TaskCare::LookOnly));
}
