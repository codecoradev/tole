//! #1542: a key typed ahead of an approval prompt never answers it, and `a`
//! (allow and always) needs a second press. The clock is stepped, never
//! slept on.

use super::*;
use crate::app::Clock;

/// Install a stepped clock; the returned handle moves it forward.
fn stepped(app: &mut App) -> Arc<Mutex<Instant>> {
    let now = Arc::new(Mutex::new(Instant::now()));
    let read = Arc::clone(&now);
    app.set_clock(Clock::new(move || *read.lock().unwrap()));
    now
}

fn step(clock: &Arc<Mutex<Instant>>, ms: u64) {
    *clock.lock().unwrap() += Duration::from_millis(ms);
}

fn ask(app: &mut App, always: bool) -> Receiver<Answer> {
    let (tx, rx) = mpsc::channel();
    let mut request = ApprovalRequest::new("run_command echo hi", Risk::Write);
    if always {
        request = request.with_always("run_command:echo -> the config");
    }
    app.on_msg(Msg::Approval(Pending::with_answer(request, move |a| {
        let _ = tx.send(a);
    })));
    drawn(app, 80);
    rx
}

fn press(app: &mut App, c: char) -> Action {
    app.on_key(key(KeyCode::Char(c)))
}

#[test]
fn a_key_before_the_prompt_has_armed_is_dropped_and_restarts_the_wait() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let rx = ask(&mut app, true);
    step(&clock, 100);
    for c in ['m', 'a', 'y', 'b', 'e'] {
        assert_eq!(press(&mut app, c), Action::None, "{c}");
        step(&clock, 120);
    }
    assert!(
        rx.try_recv().is_err(),
        "typed-ahead keys answered the prompt"
    );
    assert_eq!(app.editor.text(), "", "dropped keys never reach the draft");
    assert!(app.approval.is_some(), "still asking");
    // The last key restarted the wait: 399 ms after it is still too early.
    step(&clock, 399 - 120);
    assert_eq!(press(&mut app, 'y'), Action::None);
    assert!(rx.try_recv().is_err());
    // The same key again: only after the repeat guard, not a held key.
    step(&clock, 1000);
    press(&mut app, 'y');
    assert_eq!(rx.try_recv(), Ok(Answer::Once));
}

#[test]
fn after_the_delay_y_and_n_answer_at_once() {
    for (c, want) in [('y', Answer::Once), ('n', Answer::Deny)] {
        let mut app = App::default();
        let clock = stepped(&mut app);
        let rx = ask(&mut app, false);
        step(&clock, 400);
        assert_eq!(press(&mut app, c), Action::Redraw);
        assert_eq!(rx.try_recv(), Ok(want), "{c}");
    }
}

#[test]
fn esc_and_ctrl_c_deny_at_once_even_while_arming() {
    let mut app = App::default();
    stepped(&mut app);
    let rx = ask(&mut app, true);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Cancel);
    assert_eq!(rx.try_recv(), Ok(Answer::Deny));

    let mut app = App::default();
    stepped(&mut app);
    app.running = true;
    let rx = ask(&mut app, true);
    assert_eq!(app.on_key(ctrl('c')), Action::Cancel);
    assert_eq!(rx.try_recv(), Ok(Answer::Deny));
}

#[test]
fn always_needs_a_second_a_after_its_own_wait() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let rx = ask(&mut app, true);
    step(&clock, 400);
    assert_eq!(press(&mut app, 'a'), Action::Redraw);
    assert!(rx.try_recv().is_err(), "one `a` saves nothing");
    // A quick double press is a typed-ahead key too.
    assert_eq!(press(&mut app, 'a'), Action::None);
    assert!(rx.try_recv().is_err());
    step(&clock, 1000);
    assert!(drawn(&app, 100).contains("press [a] again"));
    press(&mut app, 'a');
    assert_eq!(rx.try_recv(), Ok(Answer::Always));
}

#[test]
fn another_key_withdraws_the_always_confirmation() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let rx = ask(&mut app, true);
    step(&clock, 400);
    press(&mut app, 'a');
    step(&clock, 400);
    assert_eq!(press(&mut app, 'x'), Action::Redraw);
    step(&clock, 400);
    assert_eq!(
        press(&mut app, 'a'),
        Action::Redraw,
        "asks to confirm again"
    );
    assert!(rx.try_recv().is_err());
    step(&clock, 400);
    press(&mut app, 'n');
    assert_eq!(rx.try_recv(), Ok(Answer::Deny));
}

#[test]
fn the_prompt_shows_its_keys_only_once_armed() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let _rx = ask(&mut app, true);
    let text = drawn(&app, 100);
    assert!(text.contains("answer keys open in a moment"), "{text}");
    assert!(!text.contains("[y] allow"), "{text}");
    assert!(!app.arm_redraw_due());
    step(&clock, 400);
    assert!(app.arm_redraw_due(), "the loop redraws once armed");
    let text = drawn(&app, 100);
    assert!(text.contains("[y] allow  [a] always"), "{text}");
    assert!(!app.arm_redraw_due());
}

#[test]
fn a_paste_at_the_prompt_restarts_the_wait() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let rx = ask(&mut app, false);
    step(&clock, 390);
    assert_eq!(app.on_input(Input::Paste("yes".into())), Action::None);
    step(&clock, 390);
    assert_eq!(press(&mut app, 'y'), Action::None, "still too early");
    assert!(rx.try_recv().is_err());
    step(&clock, 1000);
    press(&mut app, 'y');
    assert_eq!(rx.try_recv(), Ok(Answer::Once));
}
