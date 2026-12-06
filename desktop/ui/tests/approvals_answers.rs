//! The answers of the approval card: a press sends one once, the keyboard
//! reaches it, a late or lost answer sends nothing wrong, and the server's
//! word replaces the card.

mod approvals_common;
mod common;

use approvals_common::{answers, card_of, has, open, redraw};
use common::{focus as focus_on, press, settle, Tree};
use rune::accesskit::{Action, Role, Toggled};
use rune::{Key, KeyEvent, Mods};
use tole_desktop_model::approvals::{
    strings, ApprovalRequest, ApprovalsAction, Button, CardState, Decision, Outcome,
};
use tole_rune_ui::approvals::keys;

#[test]
fn a_press_on_an_answer_sends_it_once_and_the_card_stops_offering_answers() {
    let mut rt = open("approvals-card-create");
    let id = card_of(&rt).id;
    press(&mut rt, &keys::answer(&id, Button::AllowOnce));
    let intent = rt
        .state
        .shell
        .take_approval_decision()
        .expect("an answer to send");
    assert_eq!(intent.id, id);
    assert_eq!(intent.decision, Decision::AllowOnce);
    assert_eq!(rt.state.shell.take_approval_decision(), None, "taken once");
    // The card says it is sending, and has no buttons to press again.
    let card = card_of(&rt);
    assert_eq!(card.state, CardState::Answering(Decision::AllowOnce));
    assert!(has(&rt, strings::ANSWERING));
    assert!(answers(&Tree::of(&rt)).is_empty());
    assert!(!rt.accessibility_action(&keys::answer(&id, Button::AllowOnce), Action::Click, None));
    // A press the model refuses (the answer is on its way) sends nothing.
    rt.state.shell.answer_approval(&id, Decision::DontAllow);
    rt.state.shell.answer_approval(&id, Decision::AllowOnce);
    assert_eq!(rt.state.shell.take_approval_decision(), None);
    assert_eq!(rt.state.shell.approvals.pending_decisions(), 0);
}

#[test]
fn dont_allow_is_its_own_answer() {
    let mut rt = open("approvals-card-command");
    let id = card_of(&rt).id;
    press(&mut rt, &keys::answer(&id, Button::DontAllow));
    let intent = rt.state.shell.take_approval_decision().unwrap();
    assert_eq!((intent.id, intent.decision), (id, Decision::DontAllow));
}

#[test]
fn a_helpers_fingerprint_goes_with_its_answer() {
    let mut rt = open("approvals-card-helper");
    let id = card_of(&rt).id;
    press(&mut rt, &keys::answer(&id, Button::AllowOnce));
    let intent = rt.state.shell.take_approval_decision().unwrap();
    assert_eq!(intent.fingerprint.as_deref(), Some("1a2b3c4d"));
}

#[test]
fn the_keyboard_reaches_an_answer_and_space_sends_it_once() {
    let mut rt = open("approvals-card-create");
    let id = card_of(&rt).id;
    let key = keys::answer(&id, Button::AllowOnce);
    focus_on(&mut rt, &key);
    assert_eq!(Tree::of(&rt).focused_key().as_deref(), Some(key.as_str()));
    // Return does not press a button in Rune (it is for rows and links): an
    // allow is never one stray key away.
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.shell.take_approval_decision(), None);
    // Space does, once.
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    let intent = rt
        .state
        .shell
        .take_approval_decision()
        .expect("Space pressed the button");
    assert_eq!(
        (intent.id.as_str(), intent.decision),
        (id.as_str(), Decision::AllowOnce)
    );
    assert_eq!(rt.state.shell.take_approval_decision(), None);
    // The card no longer has the button to press again.
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.shell.take_approval_decision(), None);
}

#[test]
fn two_answers_to_two_cards_are_two_calls_in_order() {
    let mut rt = open("approvals-page-three-waiting");
    press(&mut rt, &keys::answer("apr-1", Button::AllowOnce));
    press(&mut rt, &keys::row("apr-4"));
    press(&mut rt, &keys::answer("apr-4", Button::DontAllow));
    let first = rt.state.shell.take_approval_decision().unwrap();
    let second = rt.state.shell.take_approval_decision().unwrap();
    assert_eq!(
        (first.id.as_str(), first.decision),
        ("apr-1", Decision::AllowOnce)
    );
    assert_eq!(
        (second.id.as_str(), second.decision),
        ("apr-4", Decision::DontAllow)
    );
    assert_eq!(rt.state.shell.take_approval_decision(), None);
}

#[test]
fn an_answer_after_the_time_ran_out_sends_nothing_and_never_allows() {
    let mut rt = open("approvals-card-time-is-up");
    let id = card_of(&rt).id;
    assert!(!card_of(&rt).answerable());
    rt.state.shell.answer_approval(&id, Decision::AllowOnce);
    settle(&mut rt);
    assert_eq!(rt.state.shell.take_approval_decision(), None);
    // The model moved it to Decided as Expired and the rail followed.
    let m = &rt.state.shell;
    assert_eq!(m.state.approvals_pending, m.approvals.queue.waiting_badge());
    assert!(m
        .approvals
        .queue
        .rows(tole_desktop_model::approvals::Tab::Waiting, m.now_ms)
        .is_empty());
}

#[test]
fn an_answer_the_host_could_not_send_says_so_and_can_be_given_again() {
    let mut rt = open("approvals-card-create");
    let id = card_of(&rt).id;
    press(&mut rt, &keys::answer(&id, Button::AllowOnce));
    let intent = rt.state.shell.take_approval_decision().unwrap();
    rt.state.shell.approval_not_sent(&intent);
    redraw(&mut rt);
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::REFUSED).is_some());
    assert_eq!(tree.key(keys::REFUSED).unwrap().role(), Role::Alert);
    assert!(has(&rt, strings::CALL_REFUSED));
    assert_eq!(answers(&tree).len(), 2, "it waits again");
    press(&mut rt, &keys::answer(&id, Button::DontAllow));
    let again = rt.state.shell.take_approval_decision().unwrap();
    assert_eq!(again.decision, Decision::DontAllow);
    // The notice was about the earlier press.
    assert!(Tree::of(&rt).key(keys::REFUSED).is_none());
}

#[test]
fn someone_else_answering_first_leaves_the_card_without_answers() {
    let mut rt = open("approvals-card-create");
    let id = card_of(&rt).id;
    press(&mut rt, &keys::answer(&id, Button::AllowOnce));
    let _ = rt.state.shell.take_approval_decision();
    rt.state.shell.approval_answer_failed(&id, true);
    redraw(&mut rt);
    // It left Waiting; its card is on the Decided tab.
    assert!(Tree::of(&rt).key(&keys::card(&id)).is_none());
    press(
        &mut rt,
        keys::tab(tole_desktop_model::approvals::Tab::Decided),
    );
    assert_eq!(card_of(&rt).state, CardState::Decided(Outcome::Closed));
    assert!(has(&rt, strings::CLOSED_NOTE));
    assert!(answers(&Tree::of(&rt)).is_empty());
}

#[test]
fn the_servers_word_replaces_the_card_with_how_it_ended() {
    let mut rt = open("approvals-card-create");
    let mut done = ApprovalRequest::new("apr-1", "write_file", "approved");
    done.session_id = Some("sess-1".into());
    let now = rt.state.shell.now_ms;
    rt.state
        .shell
        .approvals_apply(ApprovalsAction::Resolved(done, now));
    redraw(&mut rt);
    // The card leaves Waiting: nothing is picked and the list is empty.
    assert!(Tree::of(&rt).key(&keys::card("apr-1")).is_none());
    press(
        &mut rt,
        keys::tab(tole_desktop_model::approvals::Tab::Decided),
    );
    let tree = Tree::of(&rt);
    assert!(tree.key(&keys::card("apr-1")).is_some());
    assert!(has(&rt, strings::outcome_label(Outcome::Allowed)));
    assert!(answers(&tree).is_empty());
    assert_eq!(
        tree.key(&keys::row("apr-1")).unwrap().toggled(),
        Some(Toggled::True)
    );
}
