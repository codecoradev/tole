//! The scenes of the approval card inside a task (board S4): the task that
//! waits for an OK with the card of its request between the transcript and the
//! composer, and the states the card can be in there. The queue is the model's,
//! built from the sample requests of the Approvals page's scenes; only the
//! session they belong to is the task's.

use tole_desktop_model::approvals::{ApprovalRequest, ApprovalsState, Decision};
use tole_desktop_model::ShellState;

use super::fixtures::waiting;
use crate::approvals::fixtures::{
    at, create_report, delete_invoice, hostile_target, known, long_target, replace_notes,
    run_command, NOW,
};
use crate::scenes::{model_of, Scene};
use crate::ShellModel;

/// The board of the task that waits for an OK.
const BOARD: &str = "s4-allow.png";
/// The task of every scene here (the id the sim is open under).
const TASK: &str = "t-1";

/// `r` as a request of the task.
fn of_task(mut r: ApprovalRequest) -> ApprovalRequest {
    r.session_id = Some(TASK.to_owned());
    r
}

/// The task waiting, the queue as given, and `edit` applied to the model.
fn page(name: &'static str, queue: ApprovalsState, edit: impl FnOnce(&mut ShellModel)) -> Scene {
    let mut model = model_of(ShellState::placeholder());
    model
        .task
        .preview(vec![(TASK.to_owned(), waiting().sim(false))], Some(TASK));
    model.now_ms = NOW;
    model.approvals.queue = queue;
    model.sync_approvals_badge();
    edit(&mut model);
    Scene {
        name,
        board: BOARD,
        model,
        focus: None,
    }
}

fn one(name: &'static str, request: ApprovalRequest) -> Scene {
    page(name, known(vec![of_task(request)], vec![]), |_| {})
}

/// The scenes of the card in a task.
pub fn scenes() -> Vec<Scene> {
    let two = known(
        vec![
            of_task(at(create_report(), "apr-1", 3)),
            of_task(at(run_command(), "apr-4", 2)),
        ],
        vec![],
    );
    vec![
        one("task-approval-create", create_report()),
        one("task-approval-replace", replace_notes()),
        one("task-approval-delete", delete_invoice()),
        one("task-approval-command", run_command()),
        page("task-approval-two-waiting", two, |_| {}),
        // The card is a request of this task, not of the task next to it.
        page(
            "task-approval-other-task",
            known(vec![create_report()], vec![]),
            |_| {},
        ),
        page("task-approval-not-loaded", ApprovalsState::new(), |_| {}),
        page(
            "task-approval-sending",
            known(vec![of_task(create_report())], vec![]),
            |m| {
                m.answer_approval("apr-1", Decision::AllowOnce);
                let _ = m.take_approval_decision();
            },
        ),
        page(
            "task-approval-not-sent",
            known(vec![of_task(create_report())], vec![]),
            |m| {
                m.answer_approval("apr-1", Decision::AllowOnce);
                if let Some(intent) = m.take_approval_decision() {
                    m.approval_not_sent(&intent);
                }
            },
        ),
        page(
            "task-approval-time-is-up",
            known(vec![of_task(create_report())], vec![]),
            |m| m.now_ms = NOW + 901_000,
        ),
        page(
            "task-approval-details",
            known(vec![of_task(long_target())], vec![]),
            |m| m.toggle_approval_details("apr-7"),
        ),
        one("task-approval-hostile", hostile_target()),
    ]
}
