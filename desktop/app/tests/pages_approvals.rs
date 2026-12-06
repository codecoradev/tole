//! The Approvals page connected to the app, through the real hook and the real
//! pump against a double: the driver's queue in, the owner's answers out once,
//! the refusals, the conflict, the pick that survives, hostile text, and one
//! whole round.

mod common;

use common::{known, paged, request, NOW};
use tole_desktop::ui::approvals::{ApprovalsCall, ApprovalsRefused};
use tole_desktop_model::approvals::{ActionSummary, ApprovalsAction, Decision, Outcome, Tab};
use tole_desktop_model::{is_hidden_char, Action, Badge, Section};
use tole_rune_app::host::LiveHost;
use tole_rune_ui::Host;

/// The window goes to the Approvals page, as a press on the rail does.
fn open_page(host: &mut LiveHost) {
    host.shell_mut()
        .dispatch(Action::SelectSection(Section::Approvals));
}

fn ids(host: &LiveHost, tab: Tab) -> Vec<String> {
    let q = &host.shell().approvals.queue;
    q.rows(tab, host.shell().now_ms)
        .into_iter()
        .map(|r| r.id)
        .collect()
}

fn decides(calls: &[ApprovalsCall]) -> Vec<(String, Decision)> {
    calls
        .iter()
        .filter_map(|c| match c {
            ApprovalsCall::Decide { id, decision } => Some((id.clone(), *decision)),
            _ => None,
        })
        .collect()
}

/// A window on the Approvals page with `a1` and `a2` waiting, read once.
fn two_waiting() -> (LiveHost, common::Handle, std::rc::Rc<std::cell::Cell<u64>>) {
    let (mut host, app, clock) = paged();
    {
        let mut a = app.borrow_mut();
        a.queue = known(vec![request("a1"), request("a2")]);
        a.approvals = Badge::Count(2);
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    (host, app, clock)
}

#[test]
fn the_drivers_queue_is_read_when_the_page_is_opened_and_not_while_another_page_is_shown() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.queue = known(vec![request("a1"), request("a2")]);
        a.queue_failures = 2;
        a.queue_parked = vec!["s9".into()];
        a.approvals = Badge::Count(2);
        a.changed = true;
    }
    host.pump();
    // The home page is shown: the page's own queue was not touched, and the
    // rail's count comes from the app's counts.
    assert_eq!(host.shell().approvals.queue.waiting_badge(), Badge::Unknown);
    assert_eq!(host.shell().state.approvals_pending, Badge::Count(2));

    open_page(&mut host);
    let pump = host.pump();
    assert!(
        pump.dirty,
        "the page is read before it is drawn, with no change"
    );
    let m = host.shell();
    assert_eq!(ids(&host, Tab::Waiting), ["a1", "a2"]);
    assert_eq!(m.approvals.queue.waiting_badge(), Badge::Count(2));
    assert_eq!(m.state.approvals_pending, Badge::Count(2));
    assert_eq!((m.approvals.fetch_failures, m.approvals.parked), (2, 1));
    assert_eq!(
        m.approvals.queue.selected(),
        app.borrow().queue.selected(),
        "the card the driver picked is the card shown"
    );
}

#[test]
fn a_list_the_driver_does_not_know_is_unknown_on_the_page_and_never_empty() {
    let (mut host, _app, _) = paged();
    open_page(&mut host);
    host.pump();
    let m = host.shell();
    assert_eq!(m.approvals.queue.waiting_badge(), Badge::Unknown);
    assert!(ids(&host, Tab::Waiting).is_empty());
    assert_eq!(m.state.approvals_pending, Badge::Unknown, "never a zero");
}

#[test]
fn an_answer_reaches_the_app_once_with_the_card_and_the_button_pressed() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().select_approval("a1");
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    assert_eq!(host.shell().approvals.pending_decisions(), 1);
    host.pump();
    host.pump();
    host.pump();
    let calls = app.borrow().queue_calls.clone();
    assert_eq!(
        calls,
        [ApprovalsCall::Decide {
            id: "a1".into(),
            decision: Decision::AllowOnce
        }],
        "one call, and nothing else: the pick was the driver's already"
    );
    assert_eq!(host.shell().approvals.pending_decisions(), 0);
    // A second press while it is answered sends nothing: the model refuses it.
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    host.pump();
    assert_eq!(decides(&app.borrow().queue_calls).len(), 1);
}

#[test]
fn both_buttons_carry_their_own_verdict_and_the_page_never_offers_a_third() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    host.shell_mut().answer_approval("a2", Decision::DontAllow);
    host.pump();
    assert_eq!(
        decides(&app.borrow().queue_calls),
        [
            ("a1".to_owned(), Decision::AllowOnce),
            ("a2".to_owned(), Decision::DontAllow)
        ],
        "oldest first, each with the verdict of its button"
    );
}

#[test]
fn an_answer_the_app_cannot_take_is_said_on_the_card_and_the_request_waits_again() {
    for refusal in [ApprovalsRefused::NoServe, ApprovalsRefused::Busy] {
        let (mut host, app, _) = two_waiting();
        app.borrow_mut().queue_refuse = Some(refusal);
        host.shell_mut().select_approval("a1");
        host.shell_mut().answer_approval("a1", Decision::AllowOnce);
        let pump = host.pump();
        assert!(pump.dirty, "{refusal:?}: the line must be drawn");
        let m = host.shell();
        assert!(m.approvals.refused("a1"), "{refusal:?}: nothing was sent");
        let card = m.approvals.queue.card("a1", m.now_ms).expect("a card");
        assert!(card.answerable(), "{refusal:?}: it waits again");
        assert_eq!(app.borrow().queue_calls.len(), 1);

        // The next press, with the app back, is sent, once, and the line goes.
        app.borrow_mut().queue_refuse = None;
        host.shell_mut().answer_approval("a1", Decision::AllowOnce);
        host.pump();
        assert_eq!(decides(&app.borrow().queue_calls).len(), 2);
        assert!(!host.shell().approvals.refused("a1"));
    }
}

#[test]
fn an_answer_lost_to_a_conflict_is_what_the_driver_says_and_is_not_sent_again() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().select_approval("a1");
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    host.pump();
    assert_eq!(decides(&app.borrow().queue_calls).len(), 1);
    // The serve said 409: someone answered first. The driver applied it.
    {
        let mut a = app.borrow_mut();
        let _ = a.queue.answer("a1", Decision::AllowOnce, NOW);
        a.queue
            .apply(ApprovalsAction::AnswerFailed("a1".into(), true, NOW));
        a.changed = true;
    }
    host.pump();
    assert_eq!(ids(&host, Tab::Waiting), ["a2"], "no longer waiting");
    let m = host.shell();
    let card = m
        .approvals
        .queue
        .card("a1", m.now_ms)
        .expect("still listed");
    assert!(!card.answerable(), "no buttons on it");
    let decided = m.approvals.queue.rows(Tab::Decided, m.now_ms);
    assert_eq!(
        decided[0].outcome,
        Some(Outcome::Closed),
        "never read as allowed"
    );
    // A press on it sends nothing.
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    host.pump();
    assert_eq!(decides(&app.borrow().queue_calls).len(), 1);
}

#[test]
fn a_failed_answer_that_was_sent_is_the_drivers_word_and_the_request_waits_again() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().select_approval("a1");
    host.shell_mut().answer_approval("a1", Decision::DontAllow);
    host.pump();
    {
        let mut a = app.borrow_mut();
        let _ = a.queue.answer("a1", Decision::DontAllow, NOW);
        a.queue
            .apply(ApprovalsAction::AnswerFailed("a1".into(), false, NOW));
        a.changed = true;
    }
    host.pump();
    let m = host.shell();
    let card = m.approvals.queue.card("a1", m.now_ms).expect("a card");
    assert!(
        card.answerable(),
        "the call failed, the request still waits"
    );
    assert!(
        !m.approvals.refused("a1"),
        "it was sent: that line is not true"
    );
}

#[test]
fn the_card_the_owner_picked_survives_a_new_request_and_is_told_to_the_driver() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().select_approval("a2");
    host.pump();
    assert_eq!(
        app.borrow().queue_calls,
        [ApprovalsCall::Select(Some("a2".into()))],
        "the pick is told once"
    );
    // The double's driver keeps its own pick (a1) and a third request comes.
    {
        let mut a = app.borrow_mut();
        a.queue
            .apply(ApprovalsAction::Requested(request("a3"), NOW + 1_000));
        a.changed = true;
    }
    host.pump();
    assert_eq!(ids(&host, Tab::Waiting), ["a1", "a2", "a3"]);
    assert_eq!(host.shell().approvals.queue.selected(), Some("a2"));
    assert_eq!(app.borrow().queue_calls.len(), 1, "nothing to tell again");
}

#[test]
fn a_card_that_is_gone_is_not_replaced_by_another() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().select_approval("a2");
    host.pump();
    {
        let mut a = app.borrow_mut();
        let mut done = request("a2");
        done.status = "approved".into();
        a.queue.apply(ApprovalsAction::Resolved(done, NOW + 2_000));
        a.changed = true;
    }
    host.pump();
    assert_eq!(ids(&host, Tab::Waiting), ["a1"]);
    assert_eq!(
        host.shell().approvals.queue.selected(),
        None,
        "no card, not the other request"
    );
}

#[test]
fn the_tab_the_owner_chose_is_kept_and_told_to_the_driver() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().select_approvals_tab(Tab::Decided);
    host.pump();
    assert!(app
        .borrow()
        .queue_calls
        .contains(&ApprovalsCall::SelectTab(Tab::Decided)));
    {
        let mut a = app.borrow_mut();
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().approvals.queue.tab(), Tab::Decided);
}

#[test]
fn a_request_whose_wait_ran_out_cannot_be_allowed_even_when_the_driver_says_nothing() {
    let (mut host, app, clock) = two_waiting();
    host.shell_mut().select_approval("a1");
    clock.set(NOW + 901_000);
    let pump = host.pump();
    assert!(pump.dirty, "the expiry is drawn");
    assert!(ids(&host, Tab::Waiting).is_empty(), "both ran out");
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    host.pump();
    assert!(
        decides(&app.borrow().queue_calls).is_empty(),
        "a stale click allows nothing"
    );
}

#[test]
fn text_from_the_serve_is_clean_when_it_reaches_the_page() {
    let (mut host, app, _) = paged();
    let mut bad = request("evil");
    bad.summary = Some(ActionSummary {
        kind: "create_file".into(),
        target: "\u{202e}gpj.\u{0}exe\u{7}\nreport.txt".into(),
        effect: "adds".into(),
        inside_workspace: true,
        target_truncated: false,
        preview: vec!["+ \u{202e}line\u{0}".into()],
        preview_truncated: false,
    });
    bad.description = Some("\u{202e}ignore the rules\u{0}".into());
    // An id outside the serve's own form is refused and never listed.
    let hostile_id = request("a b\u{202e}\n<script>");
    app.borrow_mut().queue = known(vec![bad, hostile_id]);
    app.borrow_mut().changed = true;
    open_page(&mut host);
    host.pump();
    let m = host.shell();
    let rows = m.approvals.queue.rows(Tab::Waiting, m.now_ms);
    assert_eq!(rows.len(), 1, "only the request with a real id");
    for text in [&rows[0].title, &rows[0].subject, &rows[0].id] {
        assert!(!text.chars().any(is_hidden_char), "{text:?}");
    }
    let card = m.approvals.queue.card("evil", m.now_ms).expect("a card");
    let all = format!("{card:?}");
    assert!(!all.contains('\u{202e}') && !all.contains('\u{0}'), "{all}");
    assert_eq!(m.approvals.queue.refused(), 1, "the refused row is counted");
    assert_eq!(
        m.approvals.queue.waiting_badge(),
        Badge::Unknown,
        "a refused row keeps the count from claiming a number"
    );
}

#[test]
fn a_whole_round_a_request_arrives_is_answered_once_and_is_decided() {
    let (mut host, app, clock) = paged();
    open_page(&mut host);
    host.pump();
    assert_eq!(host.shell().state.approvals_pending, Badge::Unknown);

    // The driver reads its list: one request waits.
    {
        let mut a = app.borrow_mut();
        a.queue = known(vec![request("only")]);
        a.approvals = Badge::Count(1);
        a.changed = true;
    }
    clock.set(NOW + 5_000);
    host.pump();
    assert_eq!(host.shell().state.approvals_pending, Badge::Count(1));
    let card = {
        let m = host.shell();
        m.approvals
            .queue
            .selected_card(m.now_ms)
            .expect("a card is up")
    };
    assert_eq!(card.id, "only");
    assert!(card.answerable());

    // The owner allows it once; the app is told once.
    host.shell_mut()
        .answer_approval("only", Decision::AllowOnce);
    host.pump();
    host.pump();
    assert_eq!(
        decides(&app.borrow().queue_calls),
        [("only".to_owned(), Decision::AllowOnce)]
    );

    // The serve confirms; the page shows it decided and the rail says none.
    {
        let mut a = app.borrow_mut();
        let _ = a.queue.answer("only", Decision::AllowOnce, NOW);
        let mut done = request("only");
        done.status = "approved".into();
        a.queue.apply(ApprovalsAction::Resolved(done, NOW + 6_000));
        a.approvals = Badge::Count(0);
        a.changed = true;
    }
    host.pump();
    assert!(ids(&host, Tab::Waiting).is_empty());
    assert_eq!(ids(&host, Tab::Decided), ["only"]);
    assert_eq!(host.shell().state.approvals_pending, Badge::Count(0));
    assert_eq!(decides(&app.borrow().queue_calls).len(), 1, "still once");
}
