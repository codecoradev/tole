//! #1542 review: a held key (OS auto-repeat) never answers a prompt, and a
//! request is answered only as drawn: over an open picker, and `a` only for
//! a pattern the last frame showed.

use super::*;
use crate::app::Clock;
use crossterm::event::KeyEventKind;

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
        request = request.with_always("run_command:echo");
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

/// `y` held after answering one prompt: its first repeat (here 500 ms, after
/// the next prompt's 400 ms wait) and the ones after it do not answer.
#[test]
fn a_held_y_does_not_answer_the_next_prompt() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let first = ask(&mut app, false);
    step(&clock, 400);
    press(&mut app, 'y');
    assert_eq!(first.try_recv(), Ok(Answer::Once));
    let next = ask(&mut app, false);
    step(&clock, 500);
    for _ in 0..20 {
        assert_eq!(press(&mut app, 'y'), Action::None);
        step(&clock, 33);
    }
    assert!(next.try_recv().is_err(), "a held key answered");
    // Released, a pause, then a deliberate press answers.
    step(&clock, 1000);
    press(&mut app, 'y');
    assert_eq!(next.try_recv(), Ok(Answer::Once));
}

/// `a` held: the first press asks to confirm, its repeats never confirm.
#[test]
fn a_held_a_does_not_confirm_always() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let rx = ask(&mut app, true);
    step(&clock, 400);
    assert_eq!(press(&mut app, 'a'), Action::Redraw);
    step(&clock, 500);
    for _ in 0..20 {
        press(&mut app, 'a');
        step(&clock, 33);
    }
    assert!(rx.try_recv().is_err(), "a held `a` saved the pattern");
    step(&clock, 1000);
    press(&mut app, 'n');
    assert_eq!(rx.try_recv(), Ok(Answer::Deny));
}

/// A repeat the terminal reports as one is dropped at a prompt and restarts
/// the wait, whatever key it is.
#[test]
fn a_reported_repeat_is_dropped_and_restarts_the_wait() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let rx = ask(&mut app, false);
    step(&clock, 400);
    let mut repeat = key(KeyCode::Char('y'));
    repeat.kind = KeyEventKind::Repeat;
    assert_eq!(app.on_key(repeat), Action::None);
    assert!(rx.try_recv().is_err());
    assert_eq!(press(&mut app, 'n'), Action::None, "the wait restarted");
    step(&clock, 1000);
    press(&mut app, 'n');
    assert_eq!(rx.try_recv(), Ok(Answer::Deny));
}

/// A request that arrives while a picker is open is what the screen shows
/// (keys go to it first).
#[test]
fn a_request_is_drawn_over_an_open_picker() {
    let mut app = App::default();
    app.open_picker(PickKind::Model, vec![Item::new("model-xyz", "model-xyz")]);
    assert!(drawn(&app, 80).contains("model-xyz"));
    let _rx = ask(&mut app, false);
    let text = drawn(&app, 80);
    assert!(text.contains("? run_command echo hi"), "{text}");
    assert!(!text.contains("model-xyz"), "{text}");
}

/// `a` answers only a pattern the last frame drew: not before any frame,
/// not one that arrived after the last frame.
#[test]
fn a_answers_only_a_pattern_that_was_drawn() {
    let mut app = App::default();
    let (tx, rx) = mpsc::channel();
    app.on_msg(Msg::Approval(Pending::with_answer(
        ApprovalRequest::new("run_command echo", Risk::Write).with_always("run_command:echo"),
        move |a| {
            let _ = tx.send(a);
        },
    )));
    for _ in 0..2 {
        app.skip_arming();
        assert_eq!(press(&mut app, 'a'), Action::None, "undrawn: not an answer");
    }
    assert!(rx.try_recv().is_err());
    drawn(&app, 80);
    for _ in 0..2 {
        app.skip_arming();
        press(&mut app, 'a');
    }
    assert_eq!(rx.try_recv(), Ok(Answer::Always));
}

/// #1542 review: the wait starts with the first finished frame that shows
/// the request, not with its arrival: a stalled draw lets no key answer.
#[test]
fn no_key_answers_a_request_before_a_frame_has_shown_it() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let (tx, rx) = mpsc::channel();
    app.on_msg(Msg::Approval(Pending::with_answer(
        ApprovalRequest::new("run_command echo hi", Risk::Write),
        move |a| {
            let _ = tx.send(a);
        },
    )));
    step(&clock, 5000);
    assert_eq!(press(&mut app, 'y'), Action::None, "never drawn");
    assert!(rx.try_recv().is_err());
    step(&clock, 2000);
    drawn(&app, 80);
    step(&clock, 399);
    assert_eq!(
        press(&mut app, 'n'),
        Action::None,
        "the wait runs from the frame"
    );
    assert!(rx.try_recv().is_err());
    step(&clock, 400);
    press(&mut app, 'y');
    assert_eq!(rx.try_recv(), Ok(Answer::Once));
}

/// #1542 review: on a terminal too short for the pattern's rows, `a` is not
/// offered, whatever the width.
#[test]
fn a_terminal_too_short_for_the_pattern_offers_no_a() {
    let mut app = App::default();
    let (tx, rx) = mpsc::channel();
    app.on_msg(Msg::Approval(Pending::with_answer(
        ApprovalRequest::new("run_command echo", Risk::Write).with_always("run_command:echo"),
        move |a| {
            let _ = tx.send(a);
        },
    )));
    let mut term = Terminal::with_options(
        TestBackend::new(80, 4),
        TerminalOptions {
            viewport: Viewport::Inline(VIEWPORT_HEIGHT),
        },
    )
    .unwrap();
    term.draw(|f| app.draw(f)).unwrap();
    app.frame_shown();
    assert!(!app.always_visible("run_command:echo"));
    for _ in 0..2 {
        app.skip_arming();
        assert_eq!(press(&mut app, 'a'), Action::None);
    }
    assert!(rx.try_recv().is_err(), "a answered a cut-off pattern");
}

/// #1542 review: a one-row window has no room for the question, so drawing it
/// shows no request and `y` does not answer it.
#[test]
fn a_window_without_room_for_the_question_takes_no_answer() {
    let mut app = App::default();
    let clock = stepped(&mut app);
    let (tx, rx) = mpsc::channel();
    app.on_msg(Msg::Approval(Pending::with_answer(
        ApprovalRequest::new("run_command echo", Risk::Write),
        move |a| {
            let _ = tx.send(a);
        },
    )));
    let options = TerminalOptions {
        viewport: Viewport::Inline(VIEWPORT_HEIGHT),
    };
    let mut term = Terminal::with_options(TestBackend::new(80, 1), options).unwrap();
    term.draw(|f| app.draw(f)).unwrap();
    app.frame_shown();
    step(&clock, 5000);
    assert_eq!(press(&mut app, 'y'), Action::None);
    assert!(rx.try_recv().is_err(), "an unseen request was approved");
}
