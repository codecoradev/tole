//! The approval card (boards S4 and S5) through the accessibility tree: every
//! kind of request, the states of a card, the two answers and that an answer
//! is sent once. The words and the care are compared with the model's own card.

mod common;

use common::{focus as focus_on, press, runtime, settle, App, Tree};
use rune::accesskit::{Action, Role, Toggled};
use rune::{Key, KeyEvent, Mods, Runtime};
use tole_desktop_model::approvals::{
    strings, ApprovalCard, ApprovalsAction, ApprovalRequest, Button, CardState, Decision,
    Outcome, BUTTONS,
};
use tole_rune_ui::approvals::keys;
use tole_rune_ui::scenes;
use tole_rune_ui::ShellModel;

fn scene(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

fn open(name: &str) -> Runtime<App> {
    runtime(scene(name))
}

/// The card the model builds for the request the page shows.
fn card_of(rt: &Runtime<App>) -> ApprovalCard {
    let m = &rt.state.shell;
    m.approvals
        .queue
        .selected_card(m.now_ms)
        .expect("a card is picked")
}

/// The host changed the model from outside a press: the next frame draws it.
fn redraw(rt: &mut Runtime<App>) {
    rt.invalidate();
    settle(rt);
}

fn has(rt: &Runtime<App>, text: &str) -> bool {
    Tree::of(rt).words().iter().any(|w| w == text)
}

fn answers(tree: &Tree) -> Vec<String> {
    tree.walk()
        .into_iter()
        .filter(|n| {
            n.author_id()
                .is_some_and(|k| k.starts_with("approvals-answer-"))
        })
        .filter_map(|n| tree.name(n))
        .collect()
}

fn names() -> Vec<&'static str> {
    scenes::all()
        .into_iter()
        .map(|s| s.name)
        .filter(|n| n.starts_with("approvals-card-"))
        .collect()
}

#[test]
fn every_card_says_what_the_model_says_in_the_models_words() {
    for name in names() {
        let rt = open(name);
        let card = card_of(&rt);
        let tree = Tree::of(&rt);
        let region = tree.key(&keys::card(&card.id)).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(region.role(), Role::Region);
        assert_eq!(tree.name(region).as_deref(), Some(card.title.as_str()), "{name}");
        for text in [
            card.subject.as_str(),
            card.where_line,
            // The pill: the effect while it waits, how it ended after.
            match card.state {
                CardState::Decided(o) => strings::outcome_label(o),
                _ => card.effect_line,
            },
        ] {
            assert!(has(&rt, text), "{name}: {text:?}");
        }
        for text in [card.waits_line.clone(), card.origin.clone()].into_iter().flatten() {
            assert!(has(&rt, &text), "{name}: {text:?}");
        }
        for text in card.notes.iter().copied().chain(card.warning).chain(card.preview_note).chain(card.state_note) {
            assert!(has(&rt, text), "{name}: {text:?}");
        }
        for told in &card.also_told {
            assert!(has(&rt, told), "{name}");
        }
    }
}

#[test]
fn the_answers_are_the_models_two_buttons_in_its_order_and_never_a_third() {
    for name in names() {
        let rt = open(name);
        let card = card_of(&rt);
        let tree = Tree::of(&rt);
        let drawn = answers(&tree);
        if card.answerable() {
            let want: Vec<String> = BUTTONS.iter().map(|b| strings::button_label(*b).to_owned()).collect();
            assert_eq!(drawn, want, "{name}");
            for b in BUTTONS {
                let node = tree.key(&keys::answer(&card.id, b)).unwrap();
                assert_eq!(node.role(), Role::Button);
                assert!(!node.is_disabled());
            }
        } else {
            assert!(drawn.is_empty(), "{name}: buttons on a card that cannot be answered");
        }
        // No permanent allow, whatever the care level.
        for w in &drawn {
            assert!(!w.to_lowercase().contains("always"), "{name}: {w}");
        }
    }
}

#[test]
fn each_kind_of_request_is_titled_and_worded_by_the_model() {
    let kinds = [
        ("approvals-card-create", "Tole wants to create a file"),
        ("approvals-card-replace", "Tole wants to replace a file"),
        ("approvals-card-delete", "Tole wants to delete a file"),
        ("approvals-card-command", "Tole wants to run a program"),
        ("approvals-card-unknown", "Tole wants to use a tool it cannot describe"),
        ("approvals-card-helper", "Tole wants to run a program"),
    ];
    for (name, title) in kinds {
        let rt = open(name);
        assert_eq!(card_of(&rt).title, title, "{name}");
        let tree = Tree::of(&rt);
        assert!(tree.with_role(Role::Heading).iter().any(|h| tree.name(h).as_deref() == Some(title)), "{name}");
    }
    // A delete says that it always asks; the others do not.
    assert!(has(&open("approvals-card-delete"), strings::DELETE_NOTE));
    assert!(!has(&open("approvals-card-create"), strings::DELETE_NOTE));
    // Text Tole wrote is flagged, a command is not.
    assert!(has(&open("approvals-card-create"), strings::WARNING_MODEL_TEXT));
    assert!(!has(&open("approvals-card-command"), strings::WARNING_MODEL_TEXT));
    // An unknown tool is the most careful sentence.
    let unknown = open("approvals-card-unknown");
    assert!(has(&unknown, card_of(&unknown).effect_line));
}

#[test]
fn a_file_outside_the_working_folder_says_so_in_the_title_and_the_where_line() {
    let rt = open("approvals-card-outside");
    let card = card_of(&rt);
    assert!(card.outside_folder);
    assert!(card.title.ends_with(strings::OUTSIDE_SUFFIX));
    assert!(has(&rt, &card.title.clone()) || Tree::of(&rt).name_of(&keys::card(&card.id)).as_deref() == Some(card.title.as_str()));
    assert!(has(&rt, strings::OUTSIDE_WHERE));
}

#[test]
fn a_request_from_a_helper_says_so_and_a_notification_is_listed() {
    let rt = open("approvals-card-helper");
    assert!(has(&rt, &strings::from_helper("researcher")));
    assert!(has(&rt, &strings::also_told("gateway")));
    assert!(has(&rt, strings::LABEL_ALSO_TOLD));
}

#[test]
fn a_cut_preview_says_it_is_cut_in_the_cards_words() {
    let rt = open("approvals-card-create");
    assert!(has(&rt, &strings::more_lines(Some(9))));
    assert!(has(&rt, strings::PREVIEW_CUT));
    // The server's marker itself is never drawn as content.
    assert!(!Tree::of(&rt).words().iter().any(|w| w.contains("see the full description")));
    // A diff shows what is added and what is removed.
    let rt = open("approvals-card-replace");
    let words = Tree::of(&rt).words();
    assert!(words.iter().any(|w| w == "+") && words.iter().any(|w| w == "-"));
    assert!(words.iter().any(|w| w == "Meeting on Monday"));
    assert!(words.iter().any(|w| w == "Meeting on Tuesday"));
}

#[test]
fn a_target_of_eleven_hundred_characters_is_drawn_as_the_model_cut_it() {
    let rt = open("approvals-card-long-target");
    let card = card_of(&rt);
    assert!(card.subject_cut);
    // The fixture is 1,500 characters; what is drawn is the model's bound.
    assert!(card.subject.chars().count() < 1500);
    assert!(has(&rt, &card.subject));
    // Still answerable, with the buttons before the technical details.
    let tree = Tree::of(&rt);
    let order: Vec<_> = tree.walk().iter().filter_map(|n| n.author_id().map(str::to_owned)).collect();
    let at = |key: String| order.iter().position(|k| *k == key).unwrap();
    assert!(at(keys::answer(&card.id, Button::AllowOnce)) < at(keys::details(&card.id)));
}

#[test]
fn a_hostile_target_is_drawn_with_its_marks_visible_and_nothing_hidden() {
    for name in ["approvals-card-hostile-target", "approvals-page-hostile"] {
        let rt = open(name);
        let words = Tree::of(&rt).words();
        for w in &words {
            for c in w.chars() {
                assert!(
                    !c.is_control()
                        && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'),
                    "{name}: {w:?} holds {c:?}"
                );
            }
        }
    }
    let rt = open("approvals-card-hostile-target");
    let card = card_of(&rt);
    assert!(card.subject.contains("\\u{202e}"), "{}", card.subject);
    assert!(has(&rt, &card.subject));
}

#[test]
fn the_technical_details_open_for_one_card_and_close_again() {
    let mut rt = open("approvals-card-create");
    let id = card_of(&rt).id;
    let key = keys::details(&id);
    let tree = Tree::of(&rt);
    assert_eq!(tree.name_of(&key).as_deref(), Some(strings::SHOW_DETAILS));
    assert!(!has(&rt, strings::DETAIL_FINGERPRINT));
    press(&mut rt, &key);
    let tree = Tree::of(&rt);
    assert_eq!(tree.name_of(&key).as_deref(), Some(strings::HIDE_DETAILS));
    assert_eq!(tree.key(&key).unwrap().is_expanded(), Some(true));
    let card = card_of(&rt);
    for row in &card.details {
        assert!(has(&rt, row.label), "{}", row.label);
        assert!(has(&rt, &row.value), "{}: {}", row.label, row.value);
    }
    assert!(has(&rt, strings::NOT_REPORTED));
    // The answers are still there, above them.
    assert_eq!(answers(&tree).len(), 2);
    press(&mut rt, &key);
    assert!(!has(&rt, strings::DETAIL_FINGERPRINT));
    assert_eq!(Tree::of(&rt).name_of(&key).as_deref(), Some(strings::SHOW_DETAILS));
}

#[test]
fn another_card_starts_with_its_details_closed() {
    let mut rt = open("approvals-page-three-waiting");
    let first = card_of(&rt).id;
    press(&mut rt, &keys::details(&first));
    assert!(has(&rt, strings::DETAIL_REQUEST_ID));
    press(&mut rt, &keys::row("apr-4"));
    assert_ne!(card_of(&rt).id, first);
    assert!(!has(&rt, strings::DETAIL_REQUEST_ID));
    // And the first one is closed again when it comes back: they open for one.
    press(&mut rt, &keys::row(&first));
    assert!(!has(&rt, strings::DETAIL_REQUEST_ID));
}

#[test]
fn a_press_on_an_answer_sends_it_once_and_the_card_stops_offering_answers() {
    let mut rt = open("approvals-card-create");
    let id = card_of(&rt).id;
    press(&mut rt, &keys::answer(&id, Button::AllowOnce));
    let intent = rt.state.shell.take_approval_decision().expect("an answer to send");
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
    let intent = rt.state.shell.take_approval_decision().expect("Space pressed the button");
    assert_eq!((intent.id.as_str(), intent.decision), (id.as_str(), Decision::AllowOnce));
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
    assert_eq!((first.id.as_str(), first.decision), ("apr-1", Decision::AllowOnce));
    assert_eq!((second.id.as_str(), second.decision), ("apr-4", Decision::DontAllow));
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
    assert!(m.approvals.queue.rows(tole_desktop_model::approvals::Tab::Waiting, m.now_ms).is_empty());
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
    press(&mut rt, keys::tab(tole_desktop_model::approvals::Tab::Decided));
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
    rt.state.shell.approvals_apply(ApprovalsAction::Resolved(done, now));
    redraw(&mut rt);
    // The card leaves Waiting: nothing is picked and the list is empty.
    assert!(Tree::of(&rt).key(&keys::card("apr-1")).is_none());
    press(&mut rt, keys::tab(tole_desktop_model::approvals::Tab::Decided));
    let tree = Tree::of(&rt);
    assert!(tree.key(&keys::card("apr-1")).is_some());
    assert!(has(&rt, strings::outcome_label(Outcome::Allowed)));
    assert!(answers(&tree).is_empty());
    assert_eq!(
        tree.key(&keys::row("apr-1")).unwrap().toggled(),
        Some(Toggled::True)
    );
}

#[test]
fn a_card_that_ended_is_not_answerable_whatever_its_kind() {
    for (name, outcome) in [
        ("approvals-card-allowed", Outcome::Allowed),
        ("approvals-card-expired", Outcome::Expired),
    ] {
        let rt = open(name);
        let card = card_of(&rt);
        assert_eq!(card.state, CardState::Decided(outcome), "{name}");
        assert!(answers(&Tree::of(&rt)).is_empty(), "{name}");
        assert!(card.waits_line.is_none());
    }
    // How it ended is the pill; an expired one says it counted as not allowed.
    assert!(has(&open("approvals-card-expired"), strings::EXPIRED_NOTE));
}
