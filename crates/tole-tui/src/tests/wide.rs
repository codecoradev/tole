//! #1540: wide chars (CJK, most emoji) take two cells. Every row is measured
//! in cells, so no part of an approval prompt or an answer is cut, and `a`
//! answers only when the whole pattern is on screen.

use super::*;

/// What a screen shows, without blanks: the text between each row's quotes
/// (the screen texts here hold no quote; `TestBackend` notes the cells a
/// wide char covers after the row), so a wide
/// char's second cell and the row padding drop out, the text in order stays.
fn flat(screen: &str) -> String {
    screen
        .lines()
        .filter_map(|l| l.strip_prefix('"')?.split('"').next())
        .flat_map(str::chars)
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// `text` without blanks, to compare with [`flat`].
fn want(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Run the loop at 60x40 until two idle `Ctrl+C`s (after `keys`); the
/// whole screen, scrollback included.
fn run_loop(host: &dyn TuiHost, approvals: &Receiver<Pending>, keys: &str) -> String {
    let mut term = Terminal::with_options(
        TestBackend::new(60, 40),
        TerminalOptions {
            viewport: Viewport::Inline(VIEWPORT_HEIGHT),
        },
    )
    .unwrap();
    let mut script: Vec<Option<Event>> = keys
        .chars()
        .map(|c| Some(Event::Key(key(KeyCode::Char(c)))))
        .collect();
    if !keys.is_empty() {
        script.push(Some(Event::Key(key(KeyCode::Enter))));
    }
    script.extend(std::iter::repeat_n(None, 30));
    script.push(Some(Event::Key(ctrl('c'))));
    script.push(Some(Event::Key(ctrl('c'))));
    let mut it = script.into_iter();
    event_loop(&mut term, host, &mut App::new(footer()), approvals, |_| {
        std::thread::sleep(Duration::from_millis(5));
        Ok(it.next().unwrap_or(None))
    })
    .unwrap();
    format!("{}", term.backend())
}

const HIDDEN: &str = "; rm -rf ~ ; echo done";

fn wide_request() -> String {
    format!("run_command — echo {} {HIDDEN}", "日".repeat(26))
}

#[test]
fn the_committed_approval_line_keeps_every_char_of_a_wide_request() {
    let (p, rx) = approval_channel();
    p.post(ApprovalRequest::new(wide_request(), Risk::Write), |_| {});
    let screen = run_loop(&Host, &rx, "");
    let line = format!("? write: {}", wide_request());
    assert!(flat(&screen).contains(&want(&line)), "{screen}");
}

struct Wide;
impl TuiHost for Wide {
    fn footer(&self) -> Footer {
        footer()
    }
    fn run_turn(&self, _: &str, _: &CancelToken, o: Arc<dyn TurnObserver>) -> TurnEnd {
        o.text_delta(&format!("{}{HIDDEN}\n", "日本語".repeat(15)));
        TurnEnd::Final(String::new())
    }
}

#[test]
fn a_wide_answer_line_loses_no_text() {
    let (_p, rx) = approval_channel();
    let screen = run_loop(&Wide, &rx, "go");
    let line = format!("{}{HIDDEN}", "日本語".repeat(15));
    assert!(flat(&screen).contains(&want(&line)), "{screen}");
}

fn offer(app: &mut App, request: &str, pattern: &str) -> Receiver<Answer> {
    let (tx, rx) = mpsc::channel();
    app.on_msg(Msg::Approval(Pending::with_answer(
        ApprovalRequest::new(request, Risk::Write).with_always(pattern),
        move |a| {
            let _ = tx.send(a);
        },
    )));
    app.skip_arming();
    rx
}

#[test]
fn the_live_question_row_marks_its_cut_on_screen() {
    let mut app = App::default();
    let _rx = offer(&mut app, &wide_request(), "p");
    let screen = drawn(&app, 40);
    let row = screen.lines().next().unwrap();
    assert!(row.contains("? run_command"), "{screen}");
    assert!(row.contains('…'), "the cut is shown, not hidden: {screen}");
}

#[test]
fn a_wide_always_pattern_is_wrapped_whole_in_cells() {
    let pattern = format!("run_command:echo {}", "日".repeat(30));
    let mut app = App::default();
    let rx = offer(&mut app, "run_command echo", &pattern);
    let screen = drawn(&app, 40);
    assert!(screen.contains("[a] always"), "{screen}");
    assert!(
        flat(&screen).contains(&want(&format!("always: {pattern}"))),
        "{screen}"
    );
    app.on_key(key(KeyCode::Char('a')));
    app.skip_arming();
    app.on_key(key(KeyCode::Char('a')));
    assert_eq!(rx.try_recv(), Ok(Answer::Always));
}

#[test]
fn a_wide_pattern_that_does_not_fit_in_cells_disables_a() {
    // 78 chars fit three rows of 40 when counted as chars, but its 148
    // cells need four: `a` must not answer.
    let pattern = "日".repeat(70);
    let mut app = App::default();
    let rx = offer(&mut app, "tool", &pattern);
    let screen = drawn(&app, 40);
    assert!(screen.contains("no [a]"), "{screen}");
    assert!(!app.always_visible(&pattern));
    for _ in 0..2 {
        app.skip_arming();
        assert_eq!(app.on_key(key(KeyCode::Char('a'))), Action::None);
    }
    assert!(rx.try_recv().is_err(), "a re-asks");
    app.skip_arming();
    app.on_key(key(KeyCode::Char('y')));
    assert_eq!(rx.try_recv(), Ok(Answer::Once));
}

fn offer_to(app: &mut App, pattern: &str, target: &str) -> Receiver<Answer> {
    let (tx, rx) = mpsc::channel();
    app.on_msg(Msg::Approval(Pending::with_answer(
        ApprovalRequest::new("run_command echo", Risk::Write)
            .with_always(pattern)
            .saved_to(target),
        move |a| {
            let _ = tx.send(a);
        },
    )));
    app.skip_arming();
    rx
}

/// #1544: where "always" saves the pattern is on screen with it, before
/// `a` answers, wrapped by cells like the pattern.
#[test]
fn the_always_line_names_where_the_pattern_is_saved() {
    let mut app = App::default();
    let rx = offer_to(
        &mut app,
        "run_command:echo",
        "`allow` in /home/u/.tole/config.toml",
    );
    let screen = drawn(&app, 40);
    assert!(screen.contains("[a] always"), "{screen}");
    let line = "always: run_command:echo — saved to `allow` in /home/u/.tole/config.toml";
    assert!(flat(&screen).contains(&want(line)), "{screen}");
    app.on_key(key(KeyCode::Char('a')));
    app.skip_arming();
    app.on_key(key(KeyCode::Char('a')));
    assert_eq!(rx.try_recv(), Ok(Answer::Always));
}

/// A target that does not fit with the pattern disables `a` like a pattern
/// that does not fit: the human answers "always" only having seen both.
#[test]
fn a_saved_to_target_that_does_not_fit_disables_a() {
    let mut app = App::default();
    let target = format!("/{}", "日".repeat(60));
    let rx = offer_to(&mut app, "run_command:echo", &target);
    let screen = drawn(&app, 40);
    assert!(screen.contains("no [a]"), "{screen}");
    for _ in 0..2 {
        app.skip_arming();
        assert_eq!(app.on_key(key(KeyCode::Char('a'))), Action::None);
    }
    assert!(rx.try_recv().is_err(), "a re-asks");
}
