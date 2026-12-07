//! The card a task shows, through the real hook and the real pump against a
//! double: the queue is read while a task is shown, an answer on the task's
//! card is the same one answer as on the page's, a refusal is said on the
//! task's card, and "Open the task" asks the host once.

mod common;

use common::{decides, known, open_page, paged, request, task_view, NOW};
use tole_desktop::driver::task::LinkState;
use tole_desktop::ui::approvals::ApprovalsRefused;
use tole_desktop_model::approvals::{ApprovalsAction, Decision};
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::task::{card_id, task_card, Phase};
use tole_desktop_model::{Badge, Section};
use tole_rune_app::host::LiveHost;
use tole_rune_ui::Host;

type Double = common::Handle;

/// A window with task `sess-1` open and shown (it waits for an OK), and the
/// requests `a1` and `a2` of that task waiting in the driver's queue. The page
/// of the section is not the one shown: only the task is.
fn waiting_task() -> (LiveHost, Double) {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.tasks = vec![(
            "sess-1".into(),
            Some(task_view(Phase::WaitingApproval, None, LinkState::Live)),
        )];
        a.queue = known(vec![request("a1"), request("a2")]);
        a.approvals = Badge::Count(2);
        a.changed = true;
    }
    // The tasks hook runs after the approvals one: the task that takes the area
    // on this pump has its queue read on the next, the next frame's.
    host.pump();
    host.pump();
    assert_eq!(host.shell().task.shown(), Some("sess-1"));
    assert_ne!(host.shell().state.section, Section::Approvals);
    (host, app)
}

fn card_answerable(host: &LiveHost) -> bool {
    let m = host.shell();
    task_card(&m.approvals.queue, "sess-1", m.now_ms).is_some_and(|c| c.card.answerable())
}

#[test]
fn the_queue_is_read_while_a_task_shows_its_card_and_not_while_nothing_does() {
    let (mut host, app) = waiting_task();
    assert_eq!(
        host.shell().approvals.queue.waiting_of("sess-1"),
        ["a1", "a2"],
        "read for the task's card, with the page not shown"
    );
    // Another page takes the area: the queue is left alone again.
    host.shell_mut()
        .dispatch(tole_desktop_model::Action::SelectSection(
            Section::Automations,
        ));
    host.pump();
    {
        let mut a = app.borrow_mut();
        a.queue = known(vec![request("a1")]);
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().approvals.queue.waiting_of("sess-1").len(), 2);
    // The window comes back to the task: it is read before the card is drawn.
    host.shell_mut().request_open("sess-1");
    let pump = host.pump();
    assert!(pump.dirty);
    assert_eq!(host.shell().approvals.queue.waiting_of("sess-1"), ["a1"]);
}

#[test]
fn an_answer_on_the_task_card_reaches_the_app_once_and_the_page_cannot_send_it_again() {
    let (mut host, app) = waiting_task();
    let first = card_id(&host.shell().approvals.queue, "sess-1").unwrap();
    host.shell_mut()
        .answer_approval(&first, Decision::AllowOnce);
    app.borrow_mut().changed = true; // the driver signals before it has applied it
    host.pump();
    host.pump();
    assert_eq!(
        decides(&app.borrow().queue_calls),
        [(first.clone(), Decision::AllowOnce)],
        "one call"
    );
    assert!(!card_answerable(&host), "sent: the card has no buttons");
    // A second press on the task's card sends nothing.
    host.shell_mut()
        .answer_approval(&first, Decision::DontAllow);
    host.pump();
    assert_eq!(decides(&app.borrow().queue_calls).len(), 1);
    // The window goes to the Approvals page: the driver's copy still says
    // waiting, and the page does not bring the buttons back.
    open_page(&mut host);
    host.pump();
    let m = host.shell();
    let card = m.approvals.queue.card(&first, m.now_ms).unwrap();
    assert!(!card.answerable(), "one queue, one in-flight rule");
    host.shell_mut()
        .answer_approval(&first, Decision::AllowOnce);
    host.pump();
    assert_eq!(decides(&app.borrow().queue_calls).len(), 1);
    // The driver applies it and signals: the next request is the task's card.
    {
        let mut a = app.borrow_mut();
        let _ = a.queue.answer(&first, Decision::AllowOnce, NOW);
        let mut done = request(&first);
        done.status = "approved".into();
        a.queue.apply(ApprovalsAction::Resolved(done, NOW + 1_000));
        a.changed = true;
    }
    host.pump();
    let m = host.shell();
    let next = task_card(&m.approvals.queue, "sess-1", m.now_ms).unwrap();
    assert_ne!(next.card.id, first);
    assert!(next.card.answerable());
}

#[test]
fn an_answer_the_app_cannot_take_is_said_on_the_task_card_and_waits_again() {
    for refusal in [ApprovalsRefused::NoServe, ApprovalsRefused::Busy] {
        let (mut host, app) = waiting_task();
        app.borrow_mut().queue_refuse = Some(refusal);
        let id = card_id(&host.shell().approvals.queue, "sess-1").unwrap();
        host.shell_mut().answer_approval(&id, Decision::AllowOnce);
        let pump = host.pump();
        assert!(pump.dirty, "{refusal:?}: the line must be drawn");
        let m = host.shell();
        assert!(m.approvals.refused(&id), "{refusal:?}: nothing was sent");
        assert!(card_answerable(&host), "{refusal:?}: it waits again");
        // The next press, with the app back, goes out once and the line goes.
        app.borrow_mut().queue_refuse = None;
        host.shell_mut().answer_approval(&id, Decision::AllowOnce);
        host.pump();
        assert_eq!(decides(&app.borrow().queue_calls).len(), 2, "{refusal:?}");
        assert!(!host.shell().approvals.refused(&id));
    }
}

#[test]
fn open_the_task_asks_the_host_once_and_a_refusal_is_the_models_words() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.queue = known(vec![request("a1")]);
        a.approvals = Badge::Count(1);
        a.open_answer = Some(StartProblem::TooMany { max: 3 });
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    host.shell_mut().open_approval_task("a1");
    host.pump();
    host.pump();
    assert_eq!(app.borrow().opens, ["sess-1"], "one call to the app");
    let m = host.shell();
    assert_eq!(m.start_problem, Some(StartProblem::TooMany { max: 3 }));
    assert!(m.approvals.open_asked("a1"));
    assert!(m.task.shown().is_none(), "no task opened, the page stays");
}
