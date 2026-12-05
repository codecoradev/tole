//! The scenes of the Approvals page (board S5) and of the approval card
//! (boards S4 and S5's detail pane): every kind of request, the states of a
//! card and the states of the lists the page can be in.
//!
//! A scene is the shell on the Approvals section with a queue the model built
//! from sample requests (`fixtures`): the lists, the card and the counts are
//! the model's. The countdowns are made from the fixed clock of the scene, so
//! a render is the same every time.

use tole_desktop_model::approvals::{
    ApprovalRequest, ApprovalsAction as A, ApprovalsState, Decision, Tab,
};
use tole_desktop_model::{Action, ConnectionStatus, Section, ShellState};

use super::fixtures::{
    at, create_report, decided_three, delete_invoice, ended, from_helper, hostile_target, known,
    long_target, outside_folder, replace_notes, run_command, unknown_tool, unreadable,
    waiting_three, NOW,
};
use crate::model::ShellModel;
use crate::scenes::{model_of, Scene};

/// The board the page is compared with.
const PAGE: &str = "s5-approvals.png";
/// The board of the card (S4; the detail pane of S5 holds the same card).
const CARD: &str = "s4-allow.png";
/// A request whose time is up, seen this long after `NOW`.
const LATE: u64 = NOW + 901_000;

/// The shell on the Approvals section with `queue` as it was at `now`.
fn shell(queue: ApprovalsState, now: u64) -> ShellModel {
    let mut m = model_of(ShellState::placeholder());
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Connected));
    m.dispatch(Action::SelectSection(Section::Approvals));
    m.now_ms = now;
    m.approvals.queue = queue;
    m.sync_approvals_badge();
    m
}

fn scene(name: &'static str, board: &'static str, model: ShellModel) -> Scene {
    Scene {
        name,
        board,
        model,
        focus: None,
    }
}

fn page(name: &'static str, queue: ApprovalsState) -> Scene {
    scene(name, PAGE, shell(queue, NOW))
}

/// One waiting request, picked, as its card shows it.
fn card(name: &'static str, request: ApprovalRequest) -> Scene {
    scene(name, CARD, shell(known(vec![request], vec![]), NOW))
}

/// Every scene of the page, the lists first and then the card.
pub fn scenes() -> Vec<Scene> {
    let mut scenes = lists();
    scenes.extend(cards());
    scenes
}

fn lists() -> Vec<Scene> {
    let one = known(vec![create_report()], decided_three());
    let mut decided = known(waiting_three(), decided_three());
    decided.apply(A::SelectTab(Tab::Decided));
    let mut none_picked = known(waiting_three(), vec![]);
    none_picked.apply(A::Select(None));
    // A frame arrived and no list has been read: what is listed is certain,
    // the rest is not.
    let mut partial = ApprovalsState::new();
    partial.apply(A::Requested(create_report(), NOW));
    // A row the server sent that this app could not read.
    let mut refused = known(vec![create_report()], vec![]);
    refused.apply(A::Requested(unreadable(), NOW));
    let mut unreachable = shell(ApprovalsState::new(), NOW);
    unreachable.approvals.fetch_failures = 3;
    let mut parked = shell(known(waiting_three(), vec![]), NOW);
    parked.approvals.parked = 1;
    // The clock has moved: the request ran out and is Decided as Expired.
    let mut late = known(vec![create_report()], vec![]);
    late.apply(A::Tick(LATE));
    // The same, before the queue's clock has moved the request: it is still
    // listed, and its card says the time is up and offers no answer.
    let late_listed = known(vec![create_report()], vec![]);
    let mut sending = shell(known(waiting_three(), vec![]), NOW);
    sending.answer_approval("apr-1", Decision::AllowOnce);
    let _ = sending.take_approval_decision();
    let mut not_sent = shell(known(waiting_three(), vec![]), NOW);
    not_sent.answer_approval("apr-1", Decision::AllowOnce);
    if let Some(intent) = not_sent.take_approval_decision() {
        not_sent.approval_not_sent(&intent);
    }
    let hostile = known(vec![hostile_target(), long_target()], vec![]);
    vec![
        page("approvals-page-one-waiting", one),
        page(
            "approvals-page-three-waiting",
            known(waiting_three(), vec![]),
        ),
        page("approvals-page-decided", decided),
        page("approvals-page-none-picked", none_picked),
        page("approvals-page-empty", known(vec![], vec![])),
        page("approvals-page-unknown", ApprovalsState::new()),
        scene("approvals-page-unreachable", PAGE, unreachable),
        page("approvals-page-partial", partial),
        page("approvals-page-refused", refused),
        scene("approvals-page-parked", PAGE, parked),
        scene("approvals-page-expired", PAGE, shell(late, LATE)),
        scene(
            "approvals-page-expired-listed",
            PAGE,
            shell(late_listed, LATE),
        ),
        scene("approvals-page-sending", PAGE, sending),
        scene("approvals-page-not-sent", PAGE, not_sent),
        page("approvals-page-hostile", hostile),
        page(
            "approvals-page-long-target",
            known(vec![at(long_target(), "apr-7", 1)], vec![]),
        ),
    ]
}

fn cards() -> Vec<Scene> {
    let mut details = card("approvals-card-details", delete_invoice());
    details.model.toggle_approval_details("apr-3");
    let mut long_details = card("approvals-card-long-details", long_target());
    long_details.model.toggle_approval_details("apr-7");
    let mut answering = card("approvals-card-answering", create_report());
    answering
        .model
        .answer_approval("apr-1", Decision::AllowOnce);
    let _ = answering.model.take_approval_decision();
    let mut expired = card("approvals-card-expired", create_report());
    // The clock moved: the request left Waiting as Expired, and its card is
    // read on the Decided tab.
    expired.model.approvals_tick(LATE);
    expired.model.select_approvals_tab(Tab::Decided);
    // Not ticked: the card of a request whose time ran out while it is listed.
    let mut late_card = card("approvals-card-time-is-up", create_report());
    late_card.model.now_ms = LATE;
    let mut allowed = known(vec![], vec![ended(create_report(), "apr-1", "approved", 1)]);
    allowed.apply(A::SelectTab(Tab::Decided));
    vec![
        card("approvals-card-create", create_report()),
        card("approvals-card-replace", replace_notes()),
        card("approvals-card-delete", delete_invoice()),
        details,
        card("approvals-card-command", run_command()),
        card("approvals-card-outside", outside_folder()),
        card("approvals-card-unknown", unknown_tool()),
        card("approvals-card-long-target", long_target()),
        card("approvals-card-hostile-target", hostile_target()),
        long_details,
        card("approvals-card-helper", from_helper()),
        expired,
        late_card,
        answering,
        scene("approvals-card-allowed", CARD, shell(allowed, NOW)),
    ]
}
