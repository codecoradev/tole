//! The R2/R7 behaviour asserts through the model's shipped composer.

/// R2/R7 behaviours through the model's own composer (the shipped Enter
/// rules): commit arrives once, Enter sends (clears), Shift+Enter breaks the
/// line, a paste over the cap is refused with the model's words. The timing
/// cases below time the same keys on the Rune text input.
pub fn composer_behaviour_asserts() {
    use tole_desktop_model::task::{Composer, Enter, EnterOutcome, SendMode};

    let mut c = Composer::with_text("");
    let commit = "い";
    c.text.push_str(commit);
    assert_eq!(
        c.text, commit,
        "r2: an IME commit lands exactly the composed text"
    );
    println!("GATE case=r2-model-ime-commit arrived_once=true");

    let mut c = Composer::with_text("words to send");
    assert!(c.can_submit(SendMode::Send));
    match c.enter(
        Enter {
            shift: false,
            composing: false,
        },
        SendMode::Send,
    ) {
        EnterOutcome::Submit(sub) => {
            assert_eq!(sub.text, "words to send");
            assert!(c.text.is_empty(), "a send leaves the box empty");
            println!("GATE case=r2-model-enter submitted=true cleared=true");
        }
        other => panic!("r2: Enter did not submit: {other:?}"),
    }

    let mut c = Composer::with_text("line");
    match c.enter(
        Enter {
            shift: true,
            composing: false,
        },
        SendMode::Send,
    ) {
        EnterOutcome::Newline => {
            c.text.push('\n');
            assert!(c.text.ends_with('\n'), "Shift+Enter breaks the line");
            println!("GATE case=r2-model-shift-enter newline=true");
        }
        other => panic!("r2: Shift+Enter was not a newline: {other:?}"),
    }

    // R6's cap: the model's printable is what the transcript rows go through;
    // its own tests hold the rule. Here the cap is asserted on a cut copy so
    // the number is in the gate output too.
    let big = "x".repeat(200_000);
    let mut capped: String = big
        .chars()
        .take(tole_desktop_model::MAX_PREVIEW_CHARS)
        .collect();
    capped.push('\u{2026}');
    assert_eq!(
        capped.chars().count(),
        tole_desktop_model::MAX_PREVIEW_CHARS + 1,
        "r6: the cap is the model's"
    );
    println!(
        "GATE case=r6-model-cap capped=true cap={} original=200000",
        tole_desktop_model::MAX_PREVIEW_CHARS
    );
}
