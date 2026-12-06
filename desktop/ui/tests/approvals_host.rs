//! The clock an answer is judged by and the line "nothing was sent": what the
//! page keeps between frames, through the same methods a host calls.

use tole_desktop_model::approvals::{ApprovalRequest, ApprovalsAction as A, Decision, Tab};
use tole_desktop_model::{Action, Section};

use tole_rune_ui::task::OpenTask;
use tole_rune_ui::ShellModel;

const NOW: u64 = 1_000_000_000;

/// A request seen at `NOW` that waits `secs` seconds.
fn waits(id: &str, secs: u64) -> ApprovalRequest {
    let mut r = ApprovalRequest::new(id, "write_file", "pending");
    r.session_id = Some("sess-1".into());
    r.expires_in_secs = Some(secs);
    r
}

/// The Approvals page with `ids` waiting for 900 s, none picked.
fn page(ids: &[&str]) -> ShellModel {
    let mut m = ShellModel::default();
    m.dispatch(Action::SelectSection(Section::Approvals));
    for id in ids {
        m.approvals_apply(A::Requested(waits(id, 900), NOW));
    }
    m
}

/// `id` answered "Allow once" and the host could not send it.
fn refused(m: &mut ShellModel, id: &str) {
    m.select_approval(id);
    m.answer_approval(id, Decision::AllowOnce);
    let intent = m
        .take_approval_decision()
        .expect("the model let it through");
    m.approval_not_sent(&intent);
    assert!(m.approvals.refused(id), "the line is said for {id}");
}

#[test]
fn an_expired_request_is_not_answerable_before_any_tick() {
    let mut m = ShellModel::default();
    assert_eq!(m.now_ms, 0, "no tick, no clock of the host");
    // It waits one second; the next frame of the serve comes two seconds on.
    m.approvals_apply(A::Requested(waits("old", 1), NOW));
    m.approvals_apply(A::Requested(waits("new", 900), NOW + 2_000));
    assert_eq!(m.now_ms, NOW + 2_000, "the frame carried the time");
    m.answer_approval("old", Decision::AllowOnce);
    assert_eq!(
        m.take_approval_decision(),
        None,
        "a stale click allows nothing"
    );
    // It left Waiting as Expired; the other is still answerable.
    let waiting = m.approvals.queue.rows(Tab::Waiting, m.now_ms);
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    m.answer_approval("new", Decision::AllowOnce);
    assert!(m.take_approval_decision().is_some());
}

#[test]
fn every_action_that_carries_a_time_moves_the_clock_and_none_moves_it_back() {
    let mut m = ShellModel::default();
    m.approvals_tick(NOW);
    m.approvals_apply(A::Requested(waits("a", 900), NOW + 1_000));
    assert_eq!(m.now_ms, NOW + 1_000, "a frame between two ticks");
    m.approvals_apply(A::Resolved(waits("a", 900), NOW + 2_000));
    assert_eq!(m.now_ms, NOW + 2_000);
    m.approvals_apply(A::AnswerFailed("a".into(), false, NOW + 3_000));
    assert_eq!(m.now_ms, NOW + 3_000);
    m.approvals_apply(A::Requested(waits("b", 900), NOW));
    assert_eq!(m.now_ms, NOW + 3_000, "a late frame is not the time");
    m.approvals_tick(NOW - 5_000);
    assert_eq!(m.now_ms, NOW + 3_000, "a late tick is not the time either");
    m.approvals_tick(NOW + 8_000);
    assert_eq!(m.now_ms, NOW + 8_000, "a tick on time moves it");
    m.approvals_apply(A::ConnectionLost);
    m.approvals_apply(A::SelectTab(Tab::Decided));
    assert_eq!(m.now_ms, NOW + 8_000, "an action with no time leaves it");
}

#[test]
fn a_not_sent_report_that_arrives_after_leaving_the_section_leaves_no_line() {
    let mut m = page(&["a"]);
    m.select_approval("a");
    m.answer_approval("a", Decision::AllowOnce);
    let intent = m.take_approval_decision().expect("let through");
    m.dispatch(Action::SelectSection(Section::Automations));
    m.approval_not_sent(&intent);
    m.dispatch(Action::SelectSection(Section::Approvals));
    assert!(
        !m.approvals.refused("a"),
        "the line must not wait for the owner's return"
    );
}

#[test]
fn the_refused_line_goes_when_another_card_or_tab_is_shown() {
    let mut m = page(&["a", "b"]);
    refused(&mut m, "a");
    m.select_approval("b");
    assert!(!m.approvals.refused("a"));
    m.select_approval("a");
    assert!(
        !m.approvals.refused("a"),
        "it does not come back with the card"
    );
    refused(&mut m, "a");
    m.select_approvals_tab(Tab::Decided);
    m.select_approvals_tab(Tab::Waiting);
    m.select_approval("a");
    assert!(!m.approvals.refused("a"));
}

#[test]
fn the_refused_line_stays_on_its_card_through_changes_that_are_not_about_it() {
    let mut m = page(&["a"]);
    refused(&mut m, "a");
    m.approvals_apply(A::Requested(waits("c", 900), NOW + 1_000));
    m.approvals_tick(NOW + 2_000);
    assert!(m.approvals.refused("a"));
    // Asking again clears it, as before.
    m.answer_approval("a", Decision::DontAllow);
    assert!(!m.approvals.refused("a"));
}

#[test]
fn the_refused_line_goes_when_the_owner_leaves_the_section_and_does_not_return() {
    let mut m = page(&["a"]);
    refused(&mut m, "a");
    m.dispatch(Action::SelectSection(Section::Automations));
    assert!(!m.approvals.refused("a"));
    m.dispatch(Action::SelectSection(Section::Approvals));
    m.select_approval("a");
    assert!(!m.approvals.refused("a"));
    refused(&mut m, "a");
    m.dispatch(Action::NewTask);
    assert!(!m.approvals.refused("a"), "\"New task\" leaves it too");
}

#[test]
fn the_refused_line_goes_when_its_request_expires_or_is_decided_elsewhere() {
    let mut m = page(&["a"]);
    refused(&mut m, "a");
    m.approvals_tick(NOW + 901_000);
    assert!(!m.approvals.refused("a"), "its time ran out");

    let mut m = page(&["a"]);
    refused(&mut m, "a");
    m.approvals_apply(A::Resolved(
        ApprovalRequest::new("a", "write_file", "approved"),
        NOW + 1_000,
    ));
    assert!(!m.approvals.refused("a"), "someone answered first");

    // The clock passed its time before the host said nothing was sent: there
    // is no card to try again on, so no line.
    let mut m = page(&["a"]);
    m.select_approval("a");
    m.answer_approval("a", Decision::AllowOnce);
    let intent = m.take_approval_decision().unwrap();
    m.approvals_tick(NOW + 901_000);
    m.approval_not_sent(&intent);
    assert!(!m.approvals.refused("a"));
}

fn one_task() -> Vec<OpenTask> {
    vec![OpenTask {
        id: "sess-1".into(),
        title: None,
    }]
}

#[test]
fn opening_a_task_from_the_approvals_page_forgets_the_line_unless_it_is_that_tasks_own_card() {
    // The request belongs to `sess-1`, and a task row of another session is
    // pressed: the task has the area, the page is left, the line is not kept.
    let mut m = page(&["a"]);
    refused(&mut m, "a");
    m.task.set_open(vec![OpenTask {
        id: "sess-2".into(),
        title: None,
    }]);
    m.request_open("sess-2");
    assert_eq!(m.task.shown(), Some("sess-2"), "the task has the area");
    assert_eq!(
        m.state.section,
        Section::Approvals,
        "the section is unchanged"
    );
    assert!(!m.approvals.refused("a"), "the line is not kept for later");
    // Back on the page (a section pressed, then Approvals again): no line.
    m.dispatch(Action::SelectSection(Section::Approvals));
    m.select_approval("a");
    assert!(!m.approvals.refused("a"), "it does not return on the card");

    // The task of the request itself shows that very card, buttons and line:
    // pressing its row does not drop a line that is still true of it.
    let mut m = page(&["a"]);
    refused(&mut m, "a");
    m.task.set_open(one_task());
    m.request_open("sess-1");
    assert_eq!(m.task.shown(), Some("sess-1"));
    assert!(m.approvals.refused("a"), "the card in the task says it");
}

fn other_task() -> Vec<OpenTask> {
    vec![OpenTask {
        id: "sess-2".into(),
        title: None,
    }]
}

#[test]
fn a_not_sent_report_that_arrives_while_another_task_has_the_area_leaves_no_line() {
    let mut m = page(&["a"]);
    m.select_approval("a");
    m.answer_approval("a", Decision::AllowOnce);
    let intent = m.take_approval_decision().expect("let through");
    // A task that is not the request's has the area: its card is not on screen.
    m.task.set_open(other_task());
    m.request_open("sess-2");
    m.approval_not_sent(&intent);
    m.dispatch(Action::SelectSection(Section::Approvals));
    assert!(!m.approvals.refused("a"), "the card was not on screen");
}

#[test]
fn a_not_sent_report_that_arrives_while_the_requests_own_task_has_the_area_keeps_its_line() {
    let mut m = page(&["a"]);
    m.select_approval("a");
    m.answer_approval("a", Decision::AllowOnce);
    let intent = m.take_approval_decision().expect("let through");
    // The task of the request shows its card: that is where the owner pressed.
    m.task.set_open(one_task());
    m.request_open("sess-1");
    m.approval_not_sent(&intent);
    assert!(
        m.approvals.refused("a"),
        "the card is on screen, in the task"
    );
    // It is the task's card only: a section takes the owner away from it.
    m.dispatch(Action::SelectSection(Section::Automations));
    assert!(!m.approvals.refused("a"));
}

#[test]
fn a_press_on_a_task_the_host_does_not_open_keeps_the_page_and_its_line() {
    let mut m = page(&["a"]);
    refused(&mut m, "a");
    // Nothing is open: the host may not open it (the cap, no serve).
    m.request_open("sess-9");
    assert_eq!(m.task.shown(), None, "no task has the area");
    assert!(m.approvals.refused("a"), "the card is still on screen");
}

#[test]
fn a_task_the_host_opens_later_takes_the_area_and_the_line_goes_unless_it_owns_the_card() {
    let mut m = page(&["a"]);
    refused(&mut m, "a");
    m.request_open("sess-2");
    assert!(m.approvals.refused("a"), "not open yet: the line stays");
    m.set_open_tasks(other_task());
    assert_eq!(m.task.shown(), Some("sess-2"), "the new task has the area");
    assert!(
        !m.approvals.refused("a"),
        "the card is hidden, so is the line"
    );
    // The request's own task shows the card, so the line stays with it.
    let mut m = page(&["a"]);
    refused(&mut m, "a");
    m.request_open("sess-1");
    m.set_open_tasks(one_task());
    assert_eq!(m.task.shown(), Some("sess-1"));
    assert!(m.approvals.refused("a"), "the task shows that very card");
}
