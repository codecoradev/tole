use super::super::flow::{CallResult, Problem, RawEstimate, RawStarted};
use super::super::helpers::RawProfile;
use super::super::id::is_discussion_id;
use super::super::list::RawRow;
use super::super::report::fixtures::raw;
use super::super::standing::Liveness;
use super::*;
use crate::skills::Badge;

pub(super) fn id(s: &str) -> DiscussionId {
    DiscussionId::new(s).unwrap()
}

/// A page whose view has two helpers, a list of two discussions and a form that
/// makes a request.
pub(super) fn page() -> DiscussionsPage {
    let mut p = DiscussionsPage::default();
    let mut view = DiscussionsView::default();
    view.helpers.loaded(
        ["planner", "skeptic"]
            .map(|n| RawProfile {
                name: n.into(),
                ..RawProfile::default()
            })
            .to_vec(),
    );
    view.list.loaded(vec![
        RawRow {
            id: "which-layout".into(),
            status: "open".into(),
            ..RawRow::default()
        },
        RawRow {
            id: "done-one".into(),
            status: "closed (report)".into(),
            ..RawRow::default()
        },
    ]);
    p.adopt(view, 0);
    p.pane = Pane::New;
    p.form.question = "Which tool?".into();
    p.form.criteria = "It names one".into();
    p.form.chosen = vec!["planner".into()];
    p
}

pub(super) fn estimate_for(p: &mut DiscussionsPage) -> StartRequest {
    let request = p.form.request(&p.view.helpers).unwrap();
    let mut view = p.view.clone();
    view.estimate =
        EstimateSlot::answered(request.clone(), CallResult::Done(RawEstimate::default()));
    p.adopt(view, 0);
    request
}

pub(super) fn start_request(call: Option<DiscussionsCall>) -> StartRequest {
    match call {
        Some(DiscussionsCall::Start(r)) => r,
        other => panic!("a start, got {other:?}"),
    }
}

#[test]
fn a_start_needs_a_cost_check_of_exactly_this_form() {
    let mut p = page();
    assert_eq!(p.start_gate(), StartGate::NeedsEstimate);
    assert!(p.press_start(1).is_none(), "no estimate, no start");
    let call = p.press_estimate(0).unwrap();
    assert!(matches!(call, DiscussionsCall::Estimate(_)));
    assert_eq!(p.start_gate(), StartGate::Estimating);
    assert!(p.press_estimate(0).is_none(), "one ask at a time");
    let request = estimate_for(&mut p);
    assert_eq!(p.start_gate(), StartGate::Ready);
    // Any change to the form takes the readiness back.
    p.form.toggle_helper("skeptic");
    assert_eq!(p.start_gate(), StartGate::NeedsEstimate);
    assert!(p.press_start(1).is_none());
    p.form.toggle_helper("skeptic");
    assert_eq!(p.start_gate(), StartGate::Ready);
    p.form.set_budget(120_000);
    assert_eq!(p.start_gate(), StartGate::NeedsEstimate);
    p.form.set_budget(request.budget_tokens);
    p.form.question = "Another question".into();
    assert_eq!(p.start_gate(), StartGate::NeedsEstimate);
    p.form.question = "".into();
    assert_eq!(p.start_gate(), StartGate::Blocked(FormProblem::NoQuestion));
}

#[test]
fn one_press_sends_one_start_that_names_its_id() {
    let mut p = page();
    estimate_for(&mut p);
    let request = start_request(p.press_start(1_000));
    let id_sent = request.id.clone().expect("a start names its id");
    assert!(is_discussion_id(&id_sent), "{id_sent}");
    assert!(p.is_sending());
    assert_eq!(p.start_gate(), StartGate::Sending);
    assert!(
        p.press_start(1_001).is_none(),
        "a second press sends nothing"
    );
    assert!(
        !p.stops().contains(&DiscussionStop::Start),
        "and is not a stop"
    );
}

#[test]
fn a_start_that_failed_unlocks_and_the_retry_names_the_same_id() {
    let mut p = page();
    estimate_for(&mut p);
    let first = start_request(p.press_start(1_000));
    let mut view = p.view.clone();
    view.start_answered(first.clone(), CallResult::Unreachable);
    assert_eq!(p.adopt(view, 2_000), None);
    assert!(!p.is_sending());
    assert_eq!(p.start_gate(), StartGate::Ready);
    let again = start_request(p.press_start(3_000));
    assert_eq!(
        again.id, first.id,
        "the same attempt, so at most one discussion"
    );
    // An edit is a different request: a different id.
    let mut view = p.view.clone();
    view.start_answered(again, CallResult::Unreachable);
    p.adopt(view, 4_000);
    p.form.set_rounds(6);
    estimate_for(&mut p);
    let other = start_request(p.press_start(5_000));
    assert_ne!(other.id, first.id);
}

/// A failure of an older attempt does not unlock the one in flight.
#[test]
fn only_the_answer_for_this_attempt_unlocks_a_start() {
    let mut p = page();
    estimate_for(&mut p);
    let sent = start_request(p.press_start(1_000));
    let mut stale = sent.clone();
    stale.id = Some("d-old-1".into());
    let mut view = p.view.clone();
    view.start = StartSlot::answered(stale, CallResult::Unreachable);
    p.adopt(view, 1_500);
    assert!(p.is_sending(), "an answer for another id is not ours");
}

#[test]
fn a_start_with_no_answer_is_unlocked_after_the_timeout_with_a_note() {
    let mut p = page();
    estimate_for(&mut p);
    p.press_start(1_000);
    p.adopt(p.view.clone(), 1_000 + SEND_TIMEOUT_MS);
    assert!(p.is_sending(), "not yet");
    p.adopt(p.view.clone(), 1_001 + SEND_TIMEOUT_MS);
    assert!(!p.is_sending());
    assert_eq!(p.note, Some(Note::NoAnswer));
}

#[test]
fn a_call_the_app_could_not_take_unlocks_and_says_nothing_was_sent() {
    let mut p = page();
    estimate_for(&mut p);
    let call = p.press_start(1_000).unwrap();
    p.call_refused(&call);
    assert!(!p.is_sending());
    assert_eq!(p.note, Some(Note::NotSent));
    assert!(p.press_start(1_001).is_some(), "the owner may press again");
}

#[test]
fn a_started_discussion_opens_on_its_report_once_and_the_form_is_fresh() {
    let mut p = page();
    estimate_for(&mut p);
    let sent = start_request(p.press_start(1_000));
    let started = id(sent.id.as_deref().unwrap());
    let mut view = p.view.clone();
    view.start = StartSlot::answered(
        sent,
        CallResult::Done(RawStarted {
            id: started.as_str().into(),
        }),
    );
    let call = p.adopt(view.clone(), 2_000);
    assert_eq!(call, Some(DiscussionsCall::Select(Some(started.clone()))));
    assert_eq!(p.pane, Pane::Report(started.clone()));
    assert_eq!(p.form, NewForm::default());
    // The same answer again moves nothing: the owner may have gone elsewhere.
    p.pane = Pane::New;
    assert_eq!(p.adopt(view, 3_000), None);
    assert_eq!(p.pane, Pane::New);
}

#[test]
fn a_refused_start_keeps_the_form_and_says_why() {
    let mut p = page();
    estimate_for(&mut p);
    let sent = start_request(p.press_start(1_000));
    let mut view = p.view.clone();
    view.start = StartSlot::answered(
        sent,
        CallResult::Refused {
            status: 400,
            message: "participant \"planner\" is not a profile".into(),
        },
    );
    p.adopt(view, 2_000);
    assert_eq!(p.pane, Pane::New);
    assert_eq!(p.form.question, "Which tool?");
    let notes = p.form_notes();
    assert!(notes.iter().any(|n| n.contains("participant")), "{notes:?}");
    assert!(matches!(
        p.view.start,
        StartSlot::Failed(_, Problem::Refused(_))
    ));
}

#[test]
fn rows_and_new_switch_the_pane_and_tell_the_driver_what_to_follow() {
    let mut p = page();
    assert_eq!(p.press_row(&id("nope")), None, "not a row of the list");
    assert_eq!(p.pane, Pane::New);
    let which = id("which-layout");
    assert_eq!(
        p.press_row(&which),
        Some(DiscussionsCall::Select(Some(which.clone())))
    );
    assert_eq!(p.pane, Pane::Report(which));
    assert_eq!(p.press_new(), Some(DiscussionsCall::Select(None)));
    assert_eq!(p.pane, Pane::New);
    assert_eq!(p.press_new(), None, "nothing to unfollow");
}

#[test]
fn stop_and_resume_are_offered_only_where_the_report_allows_and_once() {
    let mut p = page();
    let which = id("which-layout");
    p.press_row(&which);
    assert!(!p.can_stop(), "the report is not read yet");
    p.view.select(Some(which.clone()));
    let mut d = raw("which-layout");
    d.state = "interrupted".into();
    p.view.report_loaded(d);
    assert!(p.can_stop() && p.can_resume());
    assert!(p
        .stops()
        .ends_with(&[DiscussionStop::Stop, DiscussionStop::Resume]));
    assert_eq!(
        p.press_resume(10),
        Some(DiscussionsCall::Resume(which.clone()))
    );
    assert!(p.press_resume(11).is_none(), "once");
    assert!(
        p.press_stop(11).is_none(),
        "and nothing else while it waits"
    );
    let mut view = p.view.clone();
    view.action = ActionSlot::answered(ActionKind::Resume, which.clone(), CallResult::Done(()));
    p.adopt(view, 20);
    assert!(p.can_stop(), "free again once answered");
    assert_eq!(p.press_stop(21), Some(DiscussionsCall::Stop(which)));
}

#[test]
fn a_closed_discussion_offers_neither() {
    let mut p = page();
    let which = id("which-layout");
    p.press_row(&which);
    p.view.select(Some(which));
    let mut d = raw("which-layout");
    d.status = "closed (report)".into();
    d.state = "closed".into();
    p.view.report_loaded(d);
    assert!(!p.can_stop() && !p.can_resume());
    assert!(p.press_stop(1).is_none() && p.press_resume(1).is_none());
}

#[test]
fn tab_visits_the_list_then_the_open_pane() {
    let mut p = page();
    let rows = |p: &DiscussionsPage| {
        p.stops()
            .iter()
            .filter(|s| matches!(s, DiscussionStop::Row(_)))
            .count()
    };
    assert_eq!(rows(&p), 2);
    let stops = p.stops();
    assert_eq!(stops[..2], [DiscussionStop::New, DiscussionStop::Refresh]);
    let at = |s: &DiscussionStop| stops.iter().position(|x| x == s).unwrap();
    assert!(at(&DiscussionStop::Row(id("which-layout"))) < at(&DiscussionStop::Question));
    assert!(at(&DiscussionStop::Question) < at(&DiscussionStop::Criteria));
    assert!(at(&DiscussionStop::Criteria) < at(&DiscussionStop::Mode(HelperMode::Owner)));
    assert!(
        at(&DiscussionStop::Mode(HelperMode::Owner))
            < at(&DiscussionStop::Helper("planner".into()))
    );
    assert!(at(&DiscussionStop::Helper("skeptic".into())) < at(&DiscussionStop::Rounds(2)));
    assert!(at(&DiscussionStop::Rounds(6)) < at(&DiscussionStop::Budget(30_000)));
    assert!(at(&DiscussionStop::Budget(250_000)) < at(&DiscussionStop::Estimate));
    assert!(!stops.contains(&DiscussionStop::Start), "not ready");
    assert!(
        !stops.contains(&DiscussionStop::Mode(HelperMode::Tole)),
        "no proposal"
    );
    estimate_for(&mut p);
    let stops = p.stops();
    assert_eq!(stops.last(), Some(&DiscussionStop::Start));
    p.pane = Pane::Empty;
    assert_eq!(p.stops().len(), 2 + 2);
}

#[test]
fn let_tole_choose_is_not_a_choice_until_there_is_a_proposal() {
    let mut p = page();
    p.set_mode(HelperMode::Tole);
    assert_eq!(p.form.mode, HelperMode::Owner);
    p.propose(&["skeptic".into(), "stranger".into()]);
    assert_eq!(p.form.proposal, Some(vec!["skeptic".into()]));
    p.set_mode(HelperMode::Tole);
    assert_eq!(p.form.mode, HelperMode::Tole);
    assert!(p.stops().contains(&DiscussionStop::Mode(HelperMode::Tole)));
    // Confirming is pressing Start for the request that names them.
    let request = estimate_for(&mut p);
    assert_eq!(request.participants, ["skeptic"]);
    assert!(p.press_start(1).is_some());
    p.propose(&["stranger".into()]);
    assert_eq!(p.form.mode, HelperMode::Owner, "nothing left to confirm");
}

#[test]
fn the_rail_count_is_the_lists() {
    let mut p = page();
    assert_eq!(p.badge(), Badge::Unknown, "an open row's state is not read");
    let mut view = p.view.clone();
    view.list
        .live_read(&id("which-layout"), Liveness::Interrupted);
    p.adopt(view, 0);
    assert_eq!(p.badge(), Badge::Count(1));
}

#[test]
fn the_bodies_are_what_was_read() {
    let mut p = DiscussionsPage::default();
    assert_eq!(p.list_body(), ListBody::Reading);
    let mut view = DiscussionsView::default();
    view.list.failed("no route");
    p.adopt(view.clone(), 0);
    assert_eq!(p.list_body(), ListBody::Failed);
    view.list.loaded(vec![]);
    p.adopt(view.clone(), 0);
    assert_eq!(
        p.list_body(),
        ListBody::Empty,
        "said only for a list that was read"
    );
    p.pane = Pane::Report(id("a"));
    assert_eq!(p.report_body(), ReportBody::Reading);
    view.select(Some(id("a")));
    view.report_failed(&id("a"), "boom");
    p.adopt(view.clone(), 0);
    assert_eq!(p.report_body(), ReportBody::Failed);
    view.report_loaded(raw("a"));
    p.adopt(view.clone(), 0);
    assert_eq!(p.report_body(), ReportBody::Show);
    assert!(!p.report_out_of_date());
    view.report_failed(&id("a"), "boom");
    p.adopt(view, 0);
    assert!(p.report_out_of_date());
}

#[test]
fn a_cost_check_is_shown_only_beside_the_form_it_was_made_for() {
    let mut p = page();
    assert!(p.shown_estimate().is_none());
    assert!(!p.estimate_is_stale());
    estimate_for(&mut p);
    assert!(p.shown_estimate().is_some());
    p.form.set_budget(250_000);
    assert!(p.shown_estimate().is_none(), "another request");
    assert!(p.estimate_is_stale());
}

#[test]
fn the_list_says_when_it_may_be_out_of_date_and_what_it_left_out() {
    let mut p = page();
    assert!(p.list_notes().is_empty());
    let mut view = p.view.clone();
    view.list.failed("no route");
    view.list.loaded_more(
        vec![RawRow {
            id: "a".into(),
            status: "open".into(),
            ..RawRow::default()
        }],
        2,
    );
    view.list.failed("no route");
    p.adopt(view, 0);
    let notes = p.list_notes();
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].contains("out of date"));
    assert_eq!(notes[1], "2 discussions are not shown.");
}

#[test]
fn a_proposal_names_each_listed_helper_once() {
    let mut p = page();
    p.propose(&["planner".into(), "planner".into(), "ghost".into()]);
    assert_eq!(p.form.proposal, Some(vec!["planner".to_owned()]));
}

#[test]
fn a_list_whose_every_row_was_left_out_is_not_an_empty_list() {
    let mut p = DiscussionsPage::default();
    let mut view = DiscussionsView::default();
    view.list.loaded(vec![]);
    p.adopt(view.clone(), 0);
    assert_eq!(p.list_body(), ListBody::Empty, "read, and none there");
    assert!(p.list_notes().is_empty());
    view.list.loaded(vec![RawRow {
        id: "A B".into(),
        status: "open".into(),
        ..RawRow::default()
    }]);
    p.adopt(view, 0);
    assert_eq!(p.list_body(), ListBody::NoneShown);
    assert_eq!(p.list_notes(), ["1 discussion is not shown."]);
}

#[test]
fn a_list_that_may_have_been_cut_says_so_beside_the_rows() {
    let mut p = DiscussionsPage::default();
    let mut view = DiscussionsView::default();
    view.list.loaded(
        (0..200)
            .map(|i| RawRow {
                id: format!("d-{i}"),
                status: "closed (report)".into(),
                ..RawRow::default()
            })
            .collect(),
    );
    p.adopt(view, 0);
    assert_eq!(p.badge(), Badge::Unknown);
    assert!(
        p.list_notes().iter().any(|n| n.contains("at most 200")),
        "{:?}",
        p.list_notes()
    );
}
