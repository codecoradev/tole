use super::*;

fn pending(app: &mut App, destructive: bool) -> Receiver<Verdict> {
    let (tx, rx) = mpsc::channel();
    let risk = if destructive {
        Risk::Destructive
    } else {
        Risk::Write
    };
    app.on_msg(Msg::Approval(Pending::new(
        ApprovalRequest::new("write_file out.txt", risk),
        move |v| {
            let _ = tx.send(v);
        },
    )));
    rx
}

#[test]
fn approval_y_allows_n_denies_other_keys_keep_asking() {
    let mut app = App::default();
    let rx = pending(&mut app, false);
    app.skip_arming();
    assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    assert!(rx.try_recv().is_err());
    app.skip_arming();
    app.on_key(key(KeyCode::Char('y')));
    assert_eq!(rx.recv().unwrap(), Verdict::Allow);
    let rx = pending(&mut app, true);
    app.skip_arming();
    app.on_key(key(KeyCode::Char('n')));
    assert_eq!(rx.recv().unwrap(), Verdict::Deny);
}

#[test]
fn approval_esc_denies_and_cancels_and_cancel_drops_to_deny() {
    let mut app = App::default();
    let rx = pending(&mut app, false);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Cancel);
    assert_eq!(rx.recv().unwrap(), Verdict::Deny);
    let rx = pending(&mut app, false);
    app.running = true;
    assert_eq!(app.on_key(ctrl('c')), Action::Cancel);
    // The cancelled approval is dropped unanswered: the drop itself delivers
    // the Deny (fail closed), once, whoever the source is.
    assert_eq!(rx.recv().unwrap(), Verdict::Deny);
    assert!(rx.try_recv().is_err(), "exactly one verdict");
}

#[test]
fn prompter_denies_when_ui_is_gone() {
    let (p, rx) = approval_channel();
    drop(rx);
    assert_eq!(p.ask(ApprovalRequest::new("x", Risk::Write)), Verdict::Deny);
}

// ---- approvals as source-agnostic state (#526) ----

/// #1041: a request worded by the shared summary keeps the summary, shows
/// the summary's own line and still carries the tier it was given.
#[test]
fn a_request_from_a_summary_shows_its_line_and_keeps_the_tier() {
    use tole_core::action_summary::{ActionEffect, ActionKind, ActionSummary};
    let s = ActionSummary::new(
        ActionKind::DeleteFile,
        "a\x1b[2J.txt",
        ActionEffect::CannotBeUndone,
        true,
    );
    let detail = "delete_file: delete file a.txt \x1b[31m → a.txt";
    let r = ApprovalRequest::from_summary(s.clone(), detail, Risk::Destructive);
    // The plain-language line first, then the tool's whole text, uncut.
    assert!(r.text().starts_with("delete the file a"), "{}", r.text());
    assert!(r
        .text()
        .contains("Cannot be undone. :: delete_file: delete file a.txt"));
    assert!(r.text().ends_with("→ a.txt"), "{}", r.text());
    assert!(!r.text().contains('\x1b'));
    let long = "x".repeat(5000);
    let long_req = ApprovalRequest::from_summary(s.clone(), &long, Risk::Write);
    assert!(
        long_req.text().ends_with(&long),
        "the tool's text is never cut"
    );
    assert_eq!(r.summary(), Some(&s));
    assert!(r.is_destructive() && !r.can_allow_always());
    assert!(ApprovalRequest::new("x", Risk::Write).summary().is_none());
}

#[test]
fn an_approval_request_is_one_safe_line_and_carries_its_risk_tier() {
    let r = ApprovalRequest::new("write_file a\x1b[2J\nb", Risk::Write);
    assert_eq!(r.text(), "write_file a\\u{1b}[2J ⏎ b");
    assert_eq!(r.risk(), Risk::Write);
    assert!(!r.is_destructive());
}

#[test]
fn allow_always_is_never_offered_for_a_destructive_call() {
    for (risk, offered) in [
        (Risk::ReadOnly, true),
        (Risk::Write, true),
        (Risk::Destructive, false),
    ] {
        let r = ApprovalRequest::new("x", risk);
        assert_eq!(r.can_allow_always(), offered, "{risk:?}");
        assert_eq!(r.is_destructive(), risk == Risk::Destructive);
    }
}

/// A source that is not a turn thread: it posts a request with a reply
/// closure (a remote adapter would POST the decision there) and never
/// blocks. Everything the UI does with it is observable on `verdicts`.
fn remote_source() -> (Prompter, Receiver<Pending>, Arc<Mutex<Vec<Verdict>>>) {
    let (p, rx) = approval_channel();
    (p, rx, Arc::new(Mutex::new(Vec::new())))
}

fn post_remote(p: &Prompter, risk: Risk, verdicts: &Arc<Mutex<Vec<Verdict>>>) -> bool {
    let sink = Arc::clone(verdicts);
    p.post(ApprovalRequest::new("remote: deploy", risk), move |v| {
        sink.lock().unwrap().push(v)
    })
}

#[test]
fn a_remote_source_gets_the_users_verdict_exactly_once() {
    for (k, want) in [('y', Verdict::Allow), ('n', Verdict::Deny)] {
        let (p, rx, verdicts) = remote_source();
        assert!(post_remote(&p, Risk::Write, &verdicts));
        let mut app = App::default();
        app.on_msg(Msg::Approval(rx.recv().unwrap()));
        assert!(
            verdicts.lock().unwrap().is_empty(),
            "nothing before the user answers"
        );
        app.skip_arming();
        app.on_key(key(KeyCode::Char(k)));
        assert_eq!(*verdicts.lock().unwrap(), [want], "{k}");
        // keys after the answer change nothing
        app.skip_arming();
        app.on_key(key(KeyCode::Char('y')));
        assert_eq!(verdicts.lock().unwrap().len(), 1);
    }
}

#[test]
fn esc_denies_and_cancels_for_a_remote_source_too() {
    let (p, rx, verdicts) = remote_source();
    post_remote(&p, Risk::Destructive, &verdicts);
    let mut app = App::default();
    app.on_msg(Msg::Approval(rx.recv().unwrap()));
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Cancel);
    assert_eq!(*verdicts.lock().unwrap(), [Verdict::Deny]);
}

#[test]
fn a_destructive_request_is_shown_as_destructive() {
    let (p, rx, verdicts) = remote_source();
    post_remote(&p, Risk::Destructive, &verdicts);
    let mut app = App::default();
    app.on_msg(Msg::Approval(rx.recv().unwrap()));
    let notes = texts(&mut app);
    assert!(
        notes
            .iter()
            .any(|n| n.starts_with("? destructive: remote: deploy")),
        "{notes:?}"
    );
}

#[test]
fn an_approval_that_never_gets_an_answer_is_denied_once_whatever_ended_it() {
    // 1. the turn ends (or is cancelled) while the approval is open
    let (p, rx, verdicts) = remote_source();
    post_remote(&p, Risk::Write, &verdicts);
    let mut app = App::default();
    app.on_msg(Msg::Approval(rx.recv().unwrap()));
    app.on_msg(Msg::Done(TurnEnd::Cancelled));
    assert_eq!(*verdicts.lock().unwrap(), [Verdict::Deny], "turn ended");

    // 2. a newer approval replaces an unanswered one
    let (p, rx, verdicts) = remote_source();
    post_remote(&p, Risk::Write, &verdicts);
    post_remote(&p, Risk::Write, &verdicts);
    let mut app = App::default();
    app.on_msg(Msg::Approval(rx.recv().unwrap()));
    app.on_msg(Msg::Approval(rx.recv().unwrap()));
    assert_eq!(
        *verdicts.lock().unwrap(),
        [Verdict::Deny],
        "the replaced one is denied"
    );

    // 3. the UI goes away with requests still queued
    let (p, rx, verdicts) = remote_source();
    post_remote(&p, Risk::Write, &verdicts);
    post_remote(&p, Risk::Write, &verdicts);
    drop(rx);
    assert_eq!(*verdicts.lock().unwrap(), [Verdict::Deny, Verdict::Deny]);

    // 4. posting to a UI that is already gone: refused, denied at once
    let (p, rx, verdicts) = remote_source();
    drop(rx);
    assert!(!post_remote(&p, Risk::Write, &verdicts));
    assert_eq!(*verdicts.lock().unwrap(), [Verdict::Deny]);
}

fn offering(app: &mut App, risk: Risk, label: bool) -> Receiver<Answer> {
    let (tx, rx) = mpsc::channel();
    let mut request = ApprovalRequest::new("todo_write", risk);
    if label {
        request = request.with_always("todo_write -> the config");
    }
    app.on_msg(Msg::Approval(Pending::with_answer(request, move |a| {
        let _ = tx.send(a);
    })));
    // On screen: `a` answers only a pattern the last frame drew.
    drawn(app, 80);
    rx
}

#[test]
fn a_answers_always_only_when_the_request_offered_it() {
    let mut app = App::default();
    let rx = offering(&mut app, Risk::Write, true);
    app.skip_arming();
    app.on_key(key(KeyCode::Char('a')));
    assert!(rx.try_recv().is_err(), "the first `a` only asks to confirm");
    app.skip_arming();
    app.on_key(key(KeyCode::Char('a')));
    assert_eq!(rx.recv().unwrap(), Answer::Always);
    // not offered: `a` is not an answer, the prompt keeps asking
    let rx = offering(&mut app, Risk::Write, false);
    app.skip_arming();
    assert_eq!(app.on_key(key(KeyCode::Char('a'))), Action::None);
    assert!(rx.try_recv().is_err());
    app.skip_arming();
    app.on_key(key(KeyCode::Char('y')));
    assert_eq!(rx.recv().unwrap(), Answer::Once);
}

#[test]
fn a_destructive_request_never_carries_an_offer() {
    let mut app = App::default();
    let rx = offering(&mut app, Risk::Destructive, true);
    app.skip_arming();
    assert_eq!(app.on_key(key(KeyCode::Char('a'))), Action::None);
    assert!(rx.try_recv().is_err());
    app.skip_arming();
    app.on_key(key(KeyCode::Char('n')));
    assert_eq!(rx.recv().unwrap(), Answer::Deny);
    assert!(ApprovalRequest::new("x", Risk::Destructive)
        .with_always("p")
        .always()
        .is_none());
}

#[test]
fn an_always_answer_without_an_offer_resolves_as_a_denial() {
    let (tx, rx) = mpsc::channel();
    let p = Pending::with_answer(ApprovalRequest::new("x", Risk::Write), move |a| {
        let _ = tx.send(a);
    });
    p.resolve_answer(Answer::Always);
    assert_eq!(rx.recv().unwrap(), Answer::Deny);
}

#[test]
fn a_note_reaches_the_transcript_without_asking_anything() {
    let (prompter, rx) = approval_channel();
    prompter.note("saved `todo_write` to /x/config.toml");
    let mut app = App::default();
    let p = rx
        .try_recv()
        .expect("the note travels the approval channel");
    app.on_msg(Msg::Approval(p));
    assert!(app.approval.is_none(), "a note is not a question");
    let text = notes(&mut app);
    assert!(text.contains("saved `todo_write`"), "{text}");
}

/// #1517: the host's note has rows of its own on the prompt, with the command
/// still on the first one, and comes before the text in the transcript.
#[test]
fn a_host_note_is_apart_from_the_text_in_the_prompt_and_the_transcript() {
    let note = "note: this rm is normally refused";
    let show = |request: ApprovalRequest| {
        let mut app = App::default();
        app.on_msg(Msg::Approval(Pending::new(request, |_| {})));
        app.skip_arming();
        (drawn(&app, 60), notes(&mut app))
    };
    let (screen, log) = show(ApprovalRequest::new("run rm -rf /w/x", Risk::Write).with_note(note));
    let rows: Vec<&str> = screen.lines().map(|l| l.trim_matches('"').trim()).collect();
    assert!(
        rows.contains(&"? run rm -rf /w/x") && rows.contains(&note),
        "{screen}"
    );
    assert!(
        log.contains(&format!("? write: {note} run rm -rf /w/x")),
        "{log}"
    );
    // The same words inside the command are only a part of its own row.
    let forged = format!("run rm '{note}'");
    let (screen, log) = show(ApprovalRequest::new(&forged, Risk::Write).with_note(""));
    assert!(screen.contains(&format!("? {forged}")), "{screen}");
    assert_eq!(screen.matches(note).count(), 1, "{screen}");
    assert!(log.contains(&format!("? write: {forged}")), "{log}");
}

#[test]
fn a_long_always_pattern_is_wrapped_whole_and_not_clipped() {
    let pattern = "run_command:cargo test --workspace --no-fail-fast --features tui,shell-tools,mcp -p tole-cli -p tole-core";
    let mut app = App::default();
    let (tx, _rx) = mpsc::channel();
    app.on_msg(Msg::Approval(Pending::with_answer(
        ApprovalRequest::new("run_command cargo test", Risk::Write).with_always(pattern),
        move |a| {
            let _ = tx.send(a);
        },
    )));
    app.skip_arming();
    let text = drawn(&app, 50);
    // every character of the pattern is on screen before `a` can be pressed
    let flat: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '"')
        .collect();
    let want: String = format!("always: {pattern}")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(flat.contains(&want), "{text}");
    assert!(text.contains("[a] always"), "{text}");
}

#[test]
fn a_pattern_that_does_not_fit_the_window_disables_a_instead_of_clipping() {
    let pattern = "x".repeat(140);
    let mut app = App::default();
    let (tx, rx) = mpsc::channel();
    app.on_msg(Msg::Approval(Pending::with_answer(
        ApprovalRequest::new("tool", Risk::Write).with_always(&pattern),
        move |a| {
            let _ = tx.send(a);
        },
    )));
    let text = drawn(&app, 40); // 3 rows of 40 hold 120 < 148 chars
    assert!(text.contains("no [a]"), "{text}");
    app.skip_arming();
    assert_eq!(app.on_key(key(KeyCode::Char('a'))), Action::None);
    assert!(rx.try_recv().is_err(), "a was ignored, still asking");
    app.skip_arming();
    app.on_key(key(KeyCode::Char('y')));
    assert_eq!(rx.recv().unwrap(), Answer::Once);
}

/// #1544: a second request while one is open is denied at once and never
/// replaces the prompt the human is reading; the first still takes its answer.
#[test]
fn a_second_approval_while_one_is_open_is_denied_and_the_first_stays() {
    let mut app = App::default();
    let first = pending(&mut app, false);
    let (tx, second) = mpsc::channel();
    app.on_msg(Msg::Approval(Pending::new(
        ApprovalRequest::new("delete_file other.txt", Risk::Write),
        move |v| {
            let _ = tx.send(v);
        },
    )));
    assert_eq!(second.try_recv(), Ok(Verdict::Deny));
    assert!(notes(&mut app).contains("denied (another approval is open): delete_file other.txt"));
    assert_eq!(
        app.approval.as_ref().map(|p| p.request().text()),
        Some("write_file out.txt")
    );
    assert!(first.try_recv().is_err(), "the first is still open");
    app.skip_arming();
    app.on_key(key(KeyCode::Char('y')));
    assert_eq!(first.recv().unwrap(), Verdict::Allow);
}
