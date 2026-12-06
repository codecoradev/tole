use serde_json::json;
use tole_client::{Discussion, DiscussionEstimate, DiscussionList, Error, Profiles};
use tole_desktop_model::discussions::{CallResult, RawSummary, Report, StartRequest, Summary};

use super::*;

fn list(n: usize) -> DiscussionList {
    serde_json::from_value(json!({
        "discussions": (0..n).map(|i| json!({
            "id": format!("d-{i}"), "status": "open", "question": "Which?",
        })).collect::<Vec<_>>(),
    }))
    .expect("a list")
}

fn discussion_json() -> Discussion {
    serde_json::from_value(json!({
        "id": "which-layout", "status": "closed (escalate: budget)",
        "question": "Which report layout?", "criteria": ["names one"],
        "participants": ["planner", "skeptic"], "budget": 60000, "max_rounds": 4,
        "tokens_used": 59000, "open_calls": 0, "state": "closed",
        "rounds": [
            {"round": 1, "speakers": ["planner", "skeptic"], "tokens": 3000, "retries": 0,
             "charged": [], "gate": "continue",
             "summary": {"kind": "digest",
                "decisions": ["Start with invoices (planner, 3)"], "claims": [],
                "disagreements": [{"topic": "Order", "positions": ["A (planner, 1)", "B (skeptic, 2)"]}],
                "open_questions": ["Who reads it?"], "actions": [], "delta": []},
             "checklist": [{"met": true, "evidence": "found"}, {"met": "yes"}]},
            {"round": 2, "speakers": ["planner"], "tokens": 1000, "retries": 1, "charged": [],
             "summary": {"kind": "verbatim", "speakers": ["planner"]}, "checklist": null, "gate": null},
            {"round": 3, "speakers": [], "tokens": 0, "retries": 0, "charged": [],
             "summary": {"kind": "something-new"}},
            {"round": 4, "speakers": [], "tokens": 0, "retries": 0, "charged": [],
             "summary": "not an object"}
        ],
        "outcome": {"gate": "escalate: budget", "why": "the token budget is spent", "text": "Report text"}
    }))
    .expect("a discussion")
}

#[test]
fn rows_are_capped_and_the_rest_is_counted() {
    let (kept, more) = rows(&list(MAX_ROWS + 7));
    assert_eq!((kept.len(), more), (MAX_ROWS, 7));
    let (kept, more) = rows(&list(3));
    assert_eq!((kept.len(), more), (3, 0));
    assert_eq!(kept[0].id, "d-0");
}

#[test]
fn a_discussion_maps_field_for_field_and_an_unknown_shape_is_no_summary() {
    let raw = discussion(&discussion_json());
    assert_eq!(raw.rounds.len(), 4);
    let RawSummary::Digest(d) = &raw.rounds[0].summary else {
        panic!("a digest")
    };
    assert_eq!(d.disagreements[0].0, "Order");
    assert_eq!(d.disagreements[0].1.len(), 2);
    assert_eq!(raw.rounds[0].checklist.len(), 2);
    assert!(raw.rounds[0].checklist[0].met);
    assert!(
        !raw.rounds[0].checklist[1].met,
        "an odd verdict is not a met one"
    );
    assert!(matches!(raw.rounds[1].summary, RawSummary::Verbatim { .. }));
    assert_eq!(raw.rounds[2].summary, RawSummary::None);
    assert_eq!(raw.rounds[3].summary, RawSummary::None);
    // The model takes it from there.
    let report = Report::new(raw).expect("a report");
    assert!(matches!(report.rounds[0].summary, Summary::Digest(_)));
    assert!(report.outcome.is_some());
}

#[test]
fn rounds_and_lines_are_bounded() {
    let mut d = discussion_json();
    d.rounds = vec![d.rounds[0].clone(); 40];
    assert!(discussion(&d).rounds.len() <= 12);
    let mut big = discussion_json();
    big.question = "x".repeat(100_000);
    assert!(discussion(&big).question.chars().count() <= 4_097);
}

#[test]
fn profiles_keep_the_start_of_the_persona() {
    let p: Profiles = serde_json::from_value(json!({
        "profiles": [{"name": "planner", "persona": "Puts the steps in order"},
                     {"name": "x", "error": "bad toml"}]
    }))
    .expect("profiles");
    let raw = profiles(&p);
    assert_eq!(raw[0].persona.as_deref(), Some("Puts the steps in order"));
    assert_eq!(raw[1].error.as_deref(), Some("bad toml"));
}

#[test]
fn the_request_carries_what_the_form_made_and_its_id() {
    let req = StartRequest {
        question: "q".into(),
        criteria: vec!["c".into()],
        participants: vec!["planner".into()],
        budget_tokens: 60_000,
        max_rounds: 4,
        id: Some("d-1-1".into()),
    };
    let body = discussion_request(&req);
    assert_eq!(body.id.as_deref(), Some("d-1-1"));
    assert_eq!(body.max_rounds, Some(4));
    assert!(
        body.files.is_empty(),
        "no background files from the desktop"
    );
    let json = serde_json::to_value(&body).expect("json");
    assert_eq!(json["participants"], json!(["planner"]));
}

#[test]
fn a_call_is_done_refused_with_its_status_or_unreachable() {
    let e: DiscussionEstimate = serde_json::from_value(json!({
        "plan": "p", "advice": [], "participants": ["a"], "max_rounds": 4, "max_calls": 20,
        "budget_tokens": 1, "round_floor_tokens": 2, "files": []
    }))
    .expect("an estimate");
    assert!(matches!(
        call_result(Some(Ok(e)), estimate),
        CallResult::Done(r) if r.max_calls == 20
    ));
    let status = Error::Status {
        status: 409,
        message: "already has a contract".into(),
        body: json!(null),
    };
    assert_eq!(
        call_result::<(), ()>(Some(Err(status)), |_| ()),
        CallResult::Refused {
            status: 409,
            message: "already has a contract".into()
        }
    );
    let io = Error::Io(std::io::Error::other("dropped"));
    assert_eq!(
        call_result::<(), ()>(Some(Err(io)), |_| ()),
        CallResult::Unreachable
    );
    assert_eq!(call_result::<(), ()>(None, |_| ()), CallResult::Unreachable);
}
