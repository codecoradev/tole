//! The window without a display: the real view and the real `poll` of the host
//! in a headless Rune runtime, read through the accessibility tree. What the
//! owner presses reaches the double once, and what the double says is drawn.

mod common;

use common::{host, running, Handle};
use rune::accesskit::{Action as A11y, Node, TreeUpdate};
use rune::{Env, Runtime};
use tole_desktop_model::strings::{self, StartProblem};
use tole_desktop_model::{OwnerAction, ServeFailure, ServeState};
use tole_rune_app::host::{view, LiveHost};
use tole_rune_app::run;
use tole_rune_ui::keys;
use tole_rune_ui::moment::keys as moment;

const VIEWPORT: (f32, f32) = (1200.0, 780.0);

/// A window on a host with a double behind it.
fn window() -> (Runtime<LiveHost>, Handle) {
    let (host, app, _) = host();
    let mut rt = Runtime::new(host, view, VIEWPORT, Env::new(true, 1.0));
    rt.set_full_keyboard_access(true);
    rt.set_tab_visits_controls(true);
    frames(&mut rt);
    (rt, app)
}

fn frames(rt: &mut Runtime<LiveHost>) {
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
}

/// What a Rune frame does: the host's own `poll`, then the frame.
fn poll(rt: &mut Runtime<LiveHost>) -> bool {
    let dirty = rt.update_if(|host, tx| run::poll(host, 0.0, tx));
    frames(rt);
    dirty
}

fn node<'a>(tree: &'a TreeUpdate, key: &str) -> Option<&'a Node> {
    tree.nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(key))
        .map(|(_, n)| n)
}

fn words(tree: &TreeUpdate) -> Vec<String> {
    let mut out = Vec::new();
    for (_, n) in &tree.nodes {
        out.extend(n.label().map(str::to_owned));
        out.extend(n.value().map(str::to_owned));
    }
    out
}

fn click(rt: &mut Runtime<LiveHost>, key: &str) {
    assert!(
        rt.accessibility_action(key, A11y::Click, None),
        "no element keyed {key} took the click"
    );
    frames(rt);
}

#[test]
fn a_starting_serve_is_said_once_by_its_moment_without_a_button() {
    let (mut rt, _app) = window();
    assert!(poll(&mut rt));
    let tree = rt.accessibility_tree();
    // The moment's region names the serve's words; the notice does not say
    // them again, so a reader hears them once.
    assert!(node(&tree, keys::NOTICE).is_none(), "said once");
    let sentence = strings::serve_state_label(&ServeState::Starting);
    let page = node(&tree, tole_rune_ui::moment::keys::PAGE).expect("the moment");
    assert!(page.label().is_some_and(|l| l.contains(&sentence)));
    assert!(
        node(&tree, keys::NOTICE_ACTION).is_none(),
        "starting has no button"
    );
}

#[test]
fn a_ready_serve_draws_no_notice_and_a_task_can_start() {
    let (mut rt, app) = window();
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        a.changed = true;
    }
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    assert!(node(&tree, keys::NOTICE).is_none());
    let start = node(&tree, keys::HOME_START).expect("the start button");
    assert!(!start.is_disabled(), "connected: a task can start");

    click(&mut rt, keys::HOME_START);
    poll(&mut rt);
    poll(&mut rt);
    assert_eq!(
        app.borrow().new_tasks,
        [Some("/w/Invoices".to_owned())],
        "once"
    );
}

#[test]
fn a_failure_draws_the_button_the_model_calls_for_and_pressing_it_retries_once() {
    let (mut rt, app) = window();
    {
        let mut a = app.borrow_mut();
        a.serve = ServeState::Failed(ServeFailure::StartFailed {
            detail: "no port".into(),
        });
        a.changed = true;
    }
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    // The moment of a failed serve draws the button; the notice, which says
    // the same in words, does not draw a second one for the same action.
    let button = node(&tree, moment::ACTION).expect("a button");
    assert_eq!(
        button.label(),
        Some(strings::owner_action_label(OwnerAction::Retry))
    );
    assert!(node(&tree, keys::NOTICE_ACTION).is_none(), "one button");

    click(&mut rt, moment::ACTION);
    assert!(poll(&mut rt));
    poll(&mut rt);
    poll(&mut rt);
    assert_eq!(app.borrow().owner_actions, [OwnerAction::Retry], "once");
    // The next view is the app's answer: it is trying again.
    {
        let mut a = app.borrow_mut();
        a.serve = ServeState::Starting;
        a.changed = true;
    }
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    assert!(node(&tree, keys::NOTICE_ACTION).is_none());
    assert!(node(&tree, moment::ACTION).is_none(), "starting has none");
}

#[test]
fn a_refused_start_is_told_on_the_home_page_in_the_models_words() {
    let (mut rt, app) = window();
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        a.changed = true;
    }
    poll(&mut rt);
    // The app will refuse the next try, but nothing was tried yet: the page
    // says nothing, and a poll with no press brings nothing up.
    app.borrow_mut().new_task_answer = Some(StartProblem::TooMany { max: 3 });
    poll(&mut rt);
    let text = strings::start_problem_text(StartProblem::TooMany { max: 3 });
    assert!(node(&rt.accessibility_tree(), keys::HOME_PROBLEM).is_none());
    assert!(!words(&rt.accessibility_tree()).contains(&text));

    click(&mut rt, keys::HOME_START);
    poll(&mut rt);
    let tree = rt.accessibility_tree();
    let problem = node(&tree, keys::HOME_PROBLEM).expect("the press brought the problem up");
    assert_eq!(problem.label(), Some(text.as_str()));
    assert!(words(&tree).contains(&text), "{:?}", words(&tree));
}

#[test]
fn the_idle_loop_asks_to_look_again_for_the_clock_and_a_poll_with_no_change_is_clean() {
    let (mut rt, _app) = window();
    assert_eq!(
        rt.wake_deadline(),
        None,
        "nothing asked before the first poll"
    );
    assert!(poll(&mut rt), "the first poll draws");
    let first = rt
        .wake_deadline()
        .expect("the poll asked to be woken for the clock");
    assert!(!poll(&mut rt), "nothing changed, nothing to draw");
    assert!(!poll(&mut rt));
    let later = rt.wake_deadline().expect("and asks again each time");
    assert!(
        later >= first,
        "the deadline is the next minute, not a spin: {first} then {later}"
    );
}

#[test]
fn the_window_closing_ends_the_app_in_order_once() {
    let (mut rt, app) = window();
    poll(&mut rt);
    rt.update(run::on_quit);
    assert_eq!(app.borrow().log.last().map(String::as_str), Some("quit"));
    // The end of `main` finds it gone, and so does a late pump.
    assert_eq!(rt.state.quit_app(), None);
    let before = app.borrow().log.len();
    poll(&mut rt);
    assert_eq!(
        app.borrow().log.len(),
        before,
        "nothing reaches an ended app"
    );
    assert_eq!(app.borrow().log.iter().filter(|l| *l == "quit").count(), 1);
}
