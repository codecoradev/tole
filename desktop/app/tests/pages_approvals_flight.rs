//! The Approvals page between the owner's answer and the driver applying it:
//! the driver's copy of the queue still shows the request as waiting, and a
//! change it signals meanwhile must not bring the buttons back.

mod common;

use common::{decides, ids, open_page, two_waiting, NOW};
use tole_desktop::ui::approvals::ApprovalsRefused;
use tole_desktop_model::approvals::{ApprovalsAction, Decision, Outcome, Tab};
use tole_rune_app::pages::approvals::GRACE_MS;
use tole_rune_ui::Host;

fn answerable(host: &tole_rune_app::host::LiveHost, id: &str) -> bool {
    let m = host.shell();
    m.approvals
        .queue
        .card(id, m.now_ms)
        .is_some_and(|c| c.answerable())
}

#[test]
fn the_card_does_not_offer_an_answer_again_while_the_driver_has_not_applied_it() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().select_approval("a1");
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    // The answer goes out on a pump that also read a change of the driver's
    // (the page is stale then), which used to latch for the next pump.
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(decides(&app.borrow().queue_calls).len(), 1);
    assert!(!answerable(&host, "a1"), "sent: no buttons");

    // Any later pump, with no signal from the driver, whose copy still says
    // "waiting": the page's own queue stands.
    host.pump();
    host.pump();
    assert!(
        !answerable(&host, "a1"),
        "the copy is not the driver's reply"
    );
    host.shell_mut().answer_approval("a1", Decision::DontAllow);
    host.pump();
    assert_eq!(
        decides(&app.borrow().queue_calls),
        [("a1".to_owned(), Decision::AllowOnce)],
        "a second press sends nothing"
    );
    assert!(answerable(&host, "a2"), "the other request is untouched");

    // The driver applies the answer and signals: the page shows its word.
    {
        let mut a = app.borrow_mut();
        let _ = a.queue.answer("a1", Decision::AllowOnce, NOW);
        let mut done = common::request("a1");
        done.status = "approved".into();
        a.queue.apply(ApprovalsAction::Resolved(done, NOW + 1_000));
        a.changed = true;
    }
    host.pump();
    assert_eq!(ids(&host, Tab::Waiting), ["a2"]);
    let m = host.shell();
    let decided = m.approvals.queue.rows(Tab::Decided, m.now_ms);
    assert_eq!(decided[0].outcome, Some(Outcome::Allowed));
}

#[test]
fn a_signal_read_on_the_pump_that_hands_the_answer_over_is_not_the_reply_to_it() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    // The driver signalled (for a new request) before the answer went out.
    app.borrow_mut().changed = true;
    host.pump();
    assert!(
        !answerable(&host, "a1"),
        "its copy cannot have seen the answer"
    );
    // The reply: the driver applied it and failed the call; its copy says so.
    {
        let mut a = app.borrow_mut();
        let _ = a.queue.answer("a1", Decision::AllowOnce, NOW);
        a.queue
            .apply(ApprovalsAction::AnswerFailed("a1".into(), false, NOW));
        a.changed = true;
    }
    host.pump();
    assert!(answerable(&host, "a1"), "the driver's word: it waits again");
}

#[test]
fn a_driver_that_never_changes_cannot_freeze_the_card_for_ever() {
    let (mut host, app, clock) = two_waiting();
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    host.pump();
    assert!(!answerable(&host, "a1"));

    // Within the grace the answer stands.
    clock.set(NOW + GRACE_MS - 1_000);
    host.pump();
    assert!(!answerable(&host, "a1"));

    // Past it, with no signal at all, the page shows what the driver says.
    clock.set(NOW + GRACE_MS + 1_000);
    let pump = host.pump();
    assert!(pump.dirty, "the card changes by the clock alone");
    assert!(answerable(&host, "a1"), "the owner may answer again");
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    host.pump();
    assert_eq!(decides(&app.borrow().queue_calls).len(), 2);
}

#[test]
fn a_clock_that_goes_back_past_the_hand_over_cannot_stretch_the_hold() {
    let (mut host, _app, clock) = two_waiting();
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    host.pump();
    assert!(!answerable(&host, "a1"));

    // The grace cannot be measured against a clock that is behind the moment
    // of the hand-over: the hold ends instead of lasting the length of the step.
    clock.set(NOW - 5_000);
    host.pump();
    assert!(
        answerable(&host, "a1"),
        "a step back ends the hold, as the grace would"
    );
}

#[test]
fn an_answer_the_app_refused_still_says_nothing_was_sent_after_a_change() {
    for refusal in [ApprovalsRefused::NoServe, ApprovalsRefused::Busy] {
        let (mut host, app, _) = two_waiting();
        app.borrow_mut().queue_refuse = Some(refusal);
        host.shell_mut().select_approval("a1");
        host.shell_mut().answer_approval("a1", Decision::AllowOnce);
        host.pump();
        app.borrow_mut().changed = true;
        host.pump();
        assert!(host.shell().approvals.refused("a1"), "{refusal:?}");
        assert!(answerable(&host, "a1"), "{refusal:?}: it waits again");

        // Nothing is in flight: the retry goes out.
        app.borrow_mut().queue_refuse = None;
        host.shell_mut().answer_approval("a1", Decision::AllowOnce);
        host.pump();
        assert_eq!(decides(&app.borrow().queue_calls).len(), 2, "{refusal:?}");
        assert!(!answerable(&host, "a1"));
    }
}

#[test]
fn leaving_the_page_and_coming_back_does_not_bring_the_buttons_back() {
    let (mut host, app, _) = two_waiting();
    host.shell_mut().answer_approval("a1", Decision::AllowOnce);
    host.pump();
    host.shell_mut()
        .dispatch(tole_desktop_model::Action::SelectSection(
            tole_desktop_model::Section::Automations,
        ));
    host.pump();
    open_page(&mut host);
    host.pump();
    assert!(!answerable(&host, "a1"));
    assert_eq!(decides(&app.borrow().queue_calls).len(), 1);
}
