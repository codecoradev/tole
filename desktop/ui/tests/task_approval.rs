//! The approval card inside a task (board S4), through the accessibility tree
//! and the keyboard: the card is the Approvals page's, from the same queue; an
//! answer is one press and one call whichever page it is made on; the links go
//! both ways; a task that waits with no request listed says so; text from
//! outside is never drawn raw.

mod approvals_common;
mod common;
mod task_support;

use approvals_common::{has, open as open_scene, redraw, scene};
use common::{press, runtime, settle, tab, Tree};
use rune::accesskit::Role;
use task_support::{element, rect};
use tole_desktop_model::approvals::{strings, ApprovalsAction as A, Button, CardState, Decision};
use tole_desktop_model::task::{card_id, task_card};
use tole_desktop_model::tokens::size;
use tole_desktop_model::{is_hidden_char, Section};
use tole_rune_ui::approvals::keys as approvals;
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::task::keys;

const TASK: &str = "t-1";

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

#[test]
fn a_waiting_task_shows_the_models_card_in_the_models_words() {
    let rt = open_scene("task-approval-create");
    let m = &rt.state.shell;
    let shown = task_card(&m.approvals.queue, TASK, m.now_ms).expect("a card");
    let card = shown.card;
    let tree = Tree::of(&rt);
    let region = tree
        .key(&approvals::card(&card.id))
        .expect("the card is drawn in the task");
    assert_eq!(region.role(), Role::Region);
    assert_eq!(tree.name(region).as_deref(), Some(card.title.as_str()));
    for text in [
        card.subject.as_str(),
        card.where_line,
        card.effect_line,
        strings::FINE_PRINT,
    ] {
        assert!(has(&rt, text), "{text:?}");
    }
    assert!(has(&rt, card.waits_line.as_deref().unwrap()));
    // The model's two answers, in its order, and the link to the page.
    assert_eq!(
        answers(&tree),
        [
            strings::button_label(Button::DontAllow),
            strings::button_label(Button::AllowOnce)
        ]
    );
    assert_eq!(
        tree.name_of(&keys::card_open(&card.id)).as_deref(),
        Some(strings::OPEN_IN_APPROVALS)
    );
    // The page of the section is not drawn under the task, the composer is.
    assert!(tree.key(approvals::PAGE).is_none());
    assert!(tree.key(&keys::composer_input(TASK)).is_some());
    assert!(tree.key(keys::CARD_MORE).is_none() && tree.key(keys::CARD_NOT_LOADED).is_none());
}

#[test]
fn a_press_in_the_task_is_one_answer_and_the_page_cannot_send_it_again() {
    let mut rt = open_scene("task-approval-create");
    press(&mut rt, &approvals::answer("apr-1", Button::AllowOnce));
    let intent = rt.state.shell.take_approval_decision().expect("one answer");
    assert_eq!(
        (intent.id.as_str(), intent.decision),
        ("apr-1", Decision::AllowOnce)
    );
    assert_eq!(rt.state.shell.take_approval_decision(), None, "taken once");
    // The same queue: the page's own card is now being answered too.
    let m = &rt.state.shell;
    let card = m.approvals.queue.card("apr-1", m.now_ms).unwrap();
    assert_eq!(card.state, CardState::Answering(Decision::AllowOnce));
    // The task's card says so and has no buttons to press again.
    assert!(has(&rt, strings::ANSWERING));
    assert!(answers(&Tree::of(&rt)).is_empty());
    // From the page, pressing again sends nothing either.
    press(&mut rt, &keys::card_open("apr-1"));
    assert_eq!(rt.state.shell.state.section, Section::Approvals);
    assert!(answers(&Tree::of(&rt)).is_empty());
    rt.state.shell.answer_approval("apr-1", Decision::DontAllow);
    assert_eq!(rt.state.shell.take_approval_decision(), None);
}

#[test]
fn dont_allow_in_the_task_is_its_own_answer_for_the_task_s_request() {
    let mut rt = open_scene("task-approval-command");
    press(&mut rt, &approvals::answer("apr-4", Button::DontAllow));
    let intent = rt.state.shell.take_approval_decision().unwrap();
    assert_eq!(
        (intent.id.as_str(), intent.decision),
        ("apr-4", Decision::DontAllow)
    );
}

#[test]
fn open_in_approvals_picks_the_request_on_the_waiting_tab_and_leaves_the_task_open() {
    let mut rt = open_scene("task-approval-two-waiting");
    let id = card_id(&rt.state.shell.approvals.queue, TASK).unwrap();
    press(&mut rt, &keys::card_open(&id));
    let m = &rt.state.shell;
    assert_eq!(m.state.section, Section::Approvals);
    assert!(m.task.shown().is_none(), "the page takes the area");
    assert_eq!(m.task.open().len(), 1, "the task stays open");
    assert_eq!(m.approvals.queue.selected(), Some(id.as_str()));
    let tree = Tree::of(&rt);
    assert!(tree.key(&approvals::card(&id)).is_some());
    assert_eq!(
        tree.name_of(&approvals::open_task(&id)).as_deref(),
        Some(strings::OPEN_THE_TASK)
    );
}

#[test]
fn open_the_task_brings_back_an_open_task_and_asks_the_host_for_any_other() {
    let mut rt = open_scene("task-approval-create");
    press(&mut rt, &keys::card_open("apr-1"));
    assert!(rt.state.shell.task.shown().is_none());
    press(&mut rt, &approvals::open_task("apr-1"));
    let m = &mut rt.state.shell;
    assert_eq!(m.task.shown(), Some(TASK));
    assert_eq!(
        m.take_open().as_deref(),
        Some(TASK),
        "the host is told once"
    );
    assert_eq!(m.take_open(), None);
    // A request of a task that is not open here: the host is asked, and if it
    // cannot, the card says why, for that card only.
    let mut rt = open_scene("approvals-card-create");
    assert!(rt.state.shell.task.open().is_empty());
    press(&mut rt, &approvals::open_task("apr-1"));
    assert_eq!(rt.state.shell.take_open().as_deref(), Some("sess-1"));
    assert!(Tree::of(&rt)
        .key(&approvals::open_task_problem("apr-1"))
        .is_none());
    rt.state.shell.start_problem =
        Some(tole_desktop_model::strings::StartProblem::TooMany { max: 3 });
    redraw(&mut rt);
    let words = tole_desktop_model::strings::start_problem_text(
        tole_desktop_model::strings::StartProblem::TooMany { max: 3 },
    );
    assert!(has(&rt, &words));
}

#[test]
fn a_request_of_a_helper_has_no_task_to_open() {
    let rt = open_scene("approvals-card-helper");
    let tree = Tree::of(&rt);
    assert!(tree.key(&approvals::open_task("dap-7")).is_none());
}

#[test]
fn the_problem_of_opening_a_task_is_not_said_under_a_card_nobody_asked_about() {
    let mut rt = open_scene("approvals-page-three-waiting");
    rt.state.shell.start_problem = Some(tole_desktop_model::strings::StartProblem::NotReady);
    redraw(&mut rt);
    let tree = Tree::of(&rt);
    assert!(tree.key(&approvals::open_task_problem("apr-1")).is_none());
}

#[test]
fn the_cards_controls_are_visited_after_the_list_and_before_the_composer() {
    let mut rt = open_scene("task-approval-create");
    let order = focus::order(&rt.state.shell);
    let at = |stop: &Stop| order.iter().position(|s| s == stop).expect("a stop");
    use tole_desktop_model::task::TaskStop as T;
    let (dont, allow, details, open, composer) = (
        at(&Stop::Task(T::CardDontAllow)),
        at(&Stop::Task(T::CardAllowOnce)),
        at(&Stop::Task(T::CardDetails)),
        at(&Stop::Task(T::CardOpenInApprovals)),
        at(&Stop::Task(T::Composer)),
    );
    assert!(dont + 1 == allow && allow < details && details < open && open < composer);
    // Real Tab presses reach exactly the keys the model's order names.
    let shell = &rt.state.shell;
    let want: Vec<String> = order.iter().filter_map(|s| focus::key(s, shell)).collect();
    assert_eq!(want.len(), order.len(), "every stop is drawn");
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    assert_eq!(seen, want);
    // Shift+Tab from nothing never lands on an answer.
    let last = order.last().unwrap();
    assert!(!matches!(
        last,
        Stop::Task(T::CardDontAllow | T::CardAllowOnce)
    ));
}

#[test]
fn a_card_that_cannot_be_answered_has_no_buttons_to_reach() {
    let rt = open_scene("task-approval-time-is-up");
    let order = focus::order(&rt.state.shell);
    use tole_desktop_model::task::TaskStop as T;
    assert!(!order.contains(&Stop::Task(T::CardAllowOnce)));
    assert!(!order.contains(&Stop::Task(T::CardDontAllow)));
    assert!(order.contains(&Stop::Task(T::CardDetails)));
    assert!(answers(&Tree::of(&rt)).is_empty());
    assert!(has(&rt, strings::EXPIRED_NOTE));
}

#[test]
fn a_task_with_more_requests_shows_the_first_and_says_how_many_more() {
    let rt = open_scene("task-approval-two-waiting");
    let m = &rt.state.shell;
    let shown = card_id(&m.approvals.queue, TASK).unwrap();
    let tree = Tree::of(&rt);
    assert!(tree.key(&approvals::card(&shown)).is_some());
    let other = ["apr-1", "apr-4"]
        .into_iter()
        .find(|i| *i != shown)
        .unwrap();
    assert!(tree.key(&approvals::card(other)).is_none(), "one card only");
    assert!(has(&rt, &strings::more_in_task(1)));
    assert_eq!(answers(&tree).len(), 2);
}

#[test]
fn a_task_that_waits_with_no_request_listed_says_where_to_look() {
    for name in ["task-approval-not-loaded", "task-approval-other-task"] {
        let rt = open_scene(name);
        let tree = Tree::of(&rt);
        assert!(tree.key(keys::CARD_NOT_LOADED).is_some(), "{name}");
        assert!(has(&rt, strings::CARD_NOT_LOADED), "{name}");
        assert!(answers(&tree).is_empty(), "{name}: no buttons to guess at");
    }
    // A task that does not wait draws no card area at all.
    let rt = open_scene("task-working");
    assert!(Tree::of(&rt).key(keys::CARD_AREA).is_none());
}

#[test]
fn an_answer_the_app_could_not_take_says_so_in_the_task_and_can_be_given_again() {
    let mut rt = open_scene("task-approval-create");
    press(&mut rt, &approvals::answer("apr-1", Button::AllowOnce));
    let intent = rt.state.shell.take_approval_decision().unwrap();
    rt.state.shell.approval_not_sent(&intent);
    redraw(&mut rt);
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(keys::CARD_REFUSED).unwrap().role(), Role::Alert);
    assert!(has(&rt, strings::CALL_REFUSED));
    assert_eq!(answers(&tree).len(), 2, "it waits again");
    press(&mut rt, &approvals::answer("apr-1", Button::DontAllow));
    assert!(rt.state.shell.take_approval_decision().is_some());
    assert!(Tree::of(&rt).key(keys::CARD_REFUSED).is_none());
}

#[test]
fn the_line_about_a_refused_answer_stays_while_the_task_shows_that_card_only() {
    let mut rt = open_scene("task-approval-not-sent");
    let m = &mut rt.state.shell;
    assert!(m.approvals.refused("apr-1"));
    // An unrelated press does not take it away from the card it is about.
    m.dispatch(tole_desktop_model::Action::ToggleSidebar);
    assert!(m.approvals.refused("apr-1"));
    // The request was decided elsewhere: no buttons, so no line.
    let now = m.now_ms;
    let mut done =
        tole_desktop_model::approvals::ApprovalRequest::new("apr-1", "write_file", "approved");
    done.session_id = Some(TASK.into());
    m.approvals_apply(A::Resolved(done, now));
    assert!(!m.approvals.refused("apr-1"));
    // Leaving for a section forgets it as before.
    let mut rt = open_scene("task-approval-not-sent");
    rt.state
        .shell
        .dispatch(tole_desktop_model::Action::SelectSection(
            Section::Automations,
        ));
    assert!(!rt.state.shell.approvals.refused("apr-1"));
}

#[test]
fn a_tall_card_scrolls_inside_its_area_and_the_composer_stays_on_screen() {
    let mut rt = open_scene("task-approval-details");
    settle(&mut rt);
    let area = rect(&rt, keys::CARD_AREA);
    assert!(
        area[3] <= size::TASK_CARD_MAX_HEIGHT + 3.0 * size::PADDING,
        "the card area is {} tall",
        area[3]
    );
    let composer = rect(&rt, &keys::composer(TASK));
    assert!(composer[1] + composer[3] <= common::VIEWPORT.1 + 0.5);
    assert!(composer[1] >= area[1] + area[3] - 0.5, "below the card");
    assert!(element(&rt, &approvals::answer("apr-7", Button::AllowOnce)).is_some());
}

#[test]
fn text_from_outside_is_never_drawn_raw_and_never_in_a_key() {
    let rt = open_scene("task-approval-hostile");
    let tree = Tree::of(&rt);
    for word in tree.words() {
        assert!(!word.chars().any(is_hidden_char), "{word:?}");
    }
    for node in tree.walk() {
        if let Some(key) = node.author_id() {
            assert!(!key.chars().any(is_hidden_char), "{key:?}");
        }
    }
    let m = scene("task-approval-hostile");
    let card = task_card(&m.approvals.queue, TASK, m.now_ms).unwrap().card;
    assert!(has(&rt, &card.subject));
    // A request whose task id is not the serve's own form is never in the queue.
    let mut m = scene("task-approval-create");
    let now = m.now_ms;
    let mut odd =
        tole_desktop_model::approvals::ApprovalRequest::new("odd-1", "write_file", "pending");
    odd.session_id = Some("t-1\u{202e}x".into());
    m.approvals_apply(A::Requested(odd, now));
    assert_eq!(m.approvals.queue.waiting_of("t-1\u{202e}x").len(), 0);
    let rt = runtime(m);
    assert!(Tree::of(&rt).key(&approvals::card("odd-1")).is_none());
}
