//! Text from the serve (a question, a digest, a profile, an error) is
//! cleaned and cut before the view holds it: through the adapter and the
//! model, in every place the page draws from. The oracle is the model's own
//! `is_hidden_char`.

use serde_json::json;
use tole_client::{Discussion, DiscussionList, Profiles};
use tole_desktop_model::discussions::{
    ActionSlot, CallResult, EstimateSlot, Problem, RawEstimate, StartSlot, Summary,
};
use tole_desktop_model::is_hidden_char;

use super::engine::{Act, Acted, Input};
use super::fixtures::*;

/// A text with a direction override, a colour escape, a zero-width space, a
/// carriage return and a NUL in it, and then a lot more.
fn bad() -> String {
    format!(
        "ev\u{202E}il\u{1b}[31m red\u{200B}\r\n\u{0}x{}",
        "y".repeat(20_000)
    )
}

/// A one-line text: clean, and cut where the model cuts it (the input is far
/// longer, so the cut is exact: `max` characters, the last one an ellipsis).
fn line_is_clean(s: &str, max: usize) {
    assert!(!s.chars().any(is_hidden_char), "hidden character in {s:?}");
    assert_eq!(s.chars().count(), max, "not cut where the model cuts it");
    assert!(s.ends_with('\u{2026}'), "a cut is marked");
}

/// Long model text keeps its line breaks and tabs, nothing else hidden, and
/// is cut at `max` characters.
fn text_is_clean(s: &str, max: usize) {
    let hidden = |c: char| is_hidden_char(c) && c != '\n' && c != '\t';
    assert!(!s.chars().any(hidden), "hidden character in {s:?}");
    assert_eq!(s.chars().count(), max, "not cut where the model cuts it");
}

#[test]
fn what_the_list_says_is_clean_and_an_id_that_could_not_be_given_is_left_out() {
    let mut t = T::new();
    let out = t.start();
    let hostile: DiscussionList = serde_json::from_value(json!({"discussions": [
        {"id": "ok", "status": "unreadable", "question": bad(), "error": bad()},
        {"id": "bad id\u{202E}", "status": "open"},
        {"id": format!("x{}", "y".repeat(5_000)), "status": "open"},
    ]}))
    .unwrap();
    t.step(Input::List(list_call(&out).unwrap(), Ok(hostile)));
    let v = t.view();
    assert_eq!((v.list.rows.len(), v.list.left_out), (1, 2));
    line_is_clean(v.list.rows[0].question.as_deref().unwrap(), 140);
    line_is_clean(v.list.rows[0].error.as_deref().unwrap(), 200);
}

#[test]
fn a_failure_message_is_clean_in_every_slot_it_can_land_in() {
    let mut t = T::new();
    let out = t.start();
    let msg = bad();
    t.step(Input::List(
        list_call(&out).unwrap(),
        Err(status_error(500, &msg)),
    ));
    t.step(Input::Profiles(
        profiles_call(&out).unwrap(),
        Err(status_error(500, &msg)),
    ));
    let v = t.view();
    for load in [&v.list.load, &v.helpers.load] {
        let tole_desktop_model::Load::Failed(m) = load else {
            panic!("failed")
        };
        line_is_clean(m, 200);
    }
}

#[test]
fn a_discussion_read_is_clean_in_the_question_the_digest_the_checks_and_the_report() {
    let mut t = T::known(&[("a", "open")], &[]);
    let hostile: Discussion = serde_json::from_value(json!({
        "id": "a", "status": "closed (report)", "question": bad(), "criteria": [bad()],
        "participants": ["planner", bad()], "budget": 1, "max_rounds": 1,
        "tokens_used": 1, "open_calls": 0, "state": "closed",
        "rounds": [{"round": 1, "speakers": ["planner", bad()], "tokens": 1, "retries": 0,
            "charged": [], "gate": "continue",
            "summary": {"kind": "digest", "decisions": [bad()], "claims": [bad()],
                "disagreements": [{"topic": bad(), "positions": [bad()]}],
                "open_questions": [bad()], "actions": [bad()], "delta": []},
            "checklist": [{"met": true, "evidence": bad()}]}],
        "outcome": {"gate": "report", "why": bad(), "text": bad()},
    }))
    .unwrap();
    let call = {
        let out = t.step(Input::Select(Some(id("a"))));
        detail_call(&out, "a").unwrap()
    };
    t.step(Input::Detail(call, id("a"), Ok(hostile)));
    let v = t.view();
    let r = v.shown_report().expect("a report");
    text_is_clean(&r.question, 4_000);
    assert_eq!(r.criteria.len(), 1);
    line_is_clean(&r.criteria[0], 600);
    assert_eq!(
        r.helpers,
        ["planner"],
        "a name the serve cannot give is dropped"
    );
    let round = &r.rounds[0];
    assert_eq!(round.speakers, ["planner"]);
    let Summary::Digest(d) = &round.summary else {
        panic!("a digest")
    };
    for lines in [&d.decisions, &d.claims, &d.open_questions, &d.actions] {
        assert_eq!(lines.len(), 1, "the line is kept, cleaned");
        line_is_clean(&lines[0], 600);
    }
    assert_eq!(d.disagreements.len(), 1);
    line_is_clean(&d.disagreements[0].topic, 600);
    assert_eq!(d.disagreements[0].positions.len(), 1);
    line_is_clean(&d.disagreements[0].positions[0], 600);
    assert_eq!(round.checks.len(), 1);
    line_is_clean(&round.checks[0].evidence, 600);
    let outcome = r.outcome.as_ref().expect("an outcome");
    line_is_clean(&outcome.why, 600);
    text_is_clean(&outcome.text, 4_000);
}

#[test]
fn a_helper_the_serve_cannot_have_named_cannot_be_chosen_and_its_role_is_clean() {
    let mut t = T::new();
    let out = t.start();
    let hostile: Profiles = serde_json::from_value(json!({"profiles": [
        {"name": "planner", "persona": bad().replace(['\r', '\n'], " ")},
        {"name": "Bad Name", "persona": "x"},
        {"name": bad()},
    ]}))
    .unwrap();
    t.step(Input::Profiles(profiles_call(&out).unwrap(), Ok(hostile)));
    let h = t.view().helpers;
    assert_eq!(h.helpers.len(), 1);
    assert_eq!(h.left_out, 2);
    line_is_clean(h.helpers[0].role.as_deref().unwrap(), 80);
}

#[test]
fn what_the_serve_says_about_an_estimate_or_a_refused_start_is_clean() {
    let mut t = T::known(&[], &[]);
    t.after(1_000);
    let req = request(None);
    let out = t.step(Input::Do(Act::Estimate(req.clone())));
    let (call, _) = act_of(&out).unwrap();
    let raw = RawEstimate {
        plan: bad(),
        advice: vec![bad(); 40],
        max_calls: 1,
        round_floor_tokens: 1,
    };
    t.acted(call, Acted::Estimated(req, CallResult::Done(raw)));
    let EstimateSlot::Ready(e) = t.view().estimate else {
        panic!("ready")
    };
    text_is_clean(&e.plan, 1_500);
    assert_eq!(e.advice.len(), 6, "at most six lines of advice are kept");
    e.advice.iter().for_each(|a| line_is_clean(a, 300));

    let req = request(Some("d-1"));
    let out = t.step(Input::Do(Act::Start(req.clone())));
    let (call, _) = act_of(&out).unwrap();
    let refusal = CallResult::Refused {
        status: 400,
        message: bad(),
    };
    t.acted(call, Acted::Started(req, refusal));
    let StartSlot::Failed(_, Problem::Refused(said)) = t.view().start else {
        panic!("a refusal with words")
    };
    line_is_clean(&said, 300);
}

#[test]
fn a_failed_read_of_the_open_report_says_the_servers_words_clean() {
    let mut t = T::known(&[("a", "open")], &[]);
    let out = t.step(Input::Select(Some(id("a"))));
    let call = detail_call(&out, "a").expect("a read of the open discussion");
    t.step(Input::Detail(call, id("a"), Err(status_error(500, &bad()))));
    let tole_desktop_model::Load::Failed(said) = t.view().report.load else {
        panic!("the report read failed")
    };
    line_is_clean(&said, 200);
}

#[test]
fn what_the_serve_says_about_a_refused_stop_or_resume_is_clean() {
    let mut t = T::known(&[("a", "open")], &[]);
    t.after(1_000);
    for stop in [true, false] {
        let act = if stop {
            Act::Stop(id("a"))
        } else {
            Act::Resume(id("a"))
        };
        let out = t.step(Input::Do(act));
        let (call, _) = act_of(&out).expect("the call goes out");
        let refusal = CallResult::Refused {
            status: 400,
            message: bad(),
        };
        let acted = if stop {
            Acted::Stopped(id("a"), refusal)
        } else {
            Acted::Resumed(id("a"), refusal)
        };
        t.acted(call, acted);
        let ActionSlot::Failed(_, _, Problem::Refused(said)) = t.view().action else {
            panic!("a refusal with words")
        };
        line_is_clean(&said, 300);
    }
}
