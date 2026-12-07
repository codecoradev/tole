//! Text a serve, the filesystem or a process gave reaches a moment only
//! cleaned and cut.

use super::*;
use crate::{is_hidden_char, Action};

/// Every kind of character the model must not draw, around plain words.
fn hostile(word: &str) -> String {
    format!(
        "\u{202e}{word}\u{200b}\n\t\u{7}\u{2028}\u{e0041}\u{feff}\u{2066}x{}",
        "y".repeat(5000)
    )
}

fn lines_of(v: &MomentView) -> Vec<String> {
    let mut out = vec![v.title.clone()];
    out.extend(v.lines.iter().cloned());
    for s in &v.steps {
        out.push(s.note.clone());
        out.push(s.label());
    }
    if let Next::Words(w) = &v.next {
        out.push(w.clone());
    }
    out.push(v.label());
    out
}

fn assert_clean(v: &MomentView) {
    for line in lines_of(v) {
        assert!(
            !line.chars().any(is_hidden_char),
            "hidden character in {line:?}"
        );
        // Outside text is cut well below what was given.
        assert!(
            line.chars().count() < 1_200,
            "{} chars",
            line.chars().count()
        );
    }
}

fn failure_line(f: &ServeFailure) -> MomentView {
    let state = ShellState::new();
    let serve = ServeState::Failed(f.clone());
    let v = moment(MomentInput {
        state: &state,
        serve: Some(&serve),
        reads: &Reads::none(),
        ai: None,
    });
    assert_eq!(v.moment, Moment::Failed);
    assert_clean(&v);
    v
}

/// The characters between `after` and `before` in `line`.
fn between<'a>(line: &'a str, after: &str, before: &str) -> &'a str {
    let from = line.find(after).expect(after) + after.len();
    let len = line[from..].find(before).expect(before);
    &line[from..from + len]
}

#[test]
fn the_last_words_of_a_serve_are_clean_and_cut_and_the_advice_after_them_survives() {
    // The text is written out here, not taken from the function that builds it:
    // a cut that swallowed the advice, or none at all, must fail.
    let long = hostile("boom");
    let start = failure_line(&ServeFailure::StartFailed {
        detail: long.clone(),
    });
    let line = &start.lines[0];
    assert!(line.starts_with("Tole did not start: boom"), "{line}");
    let detail = line.strip_prefix("Tole did not start: ").unwrap();
    assert_eq!(detail.chars().count(), 160, "cut at 160, with its mark");
    assert!(detail.ends_with('\u{2026}'));

    let gave_up = failure_line(&ServeFailure::GaveUp {
        attempts: 3,
        detail: long.clone(),
    });
    let line = &gave_up.lines[0];
    let head = "Tole stopped 3 times in a row and the desktop gave up: boom";
    assert!(line.starts_with(head), "{line}");
    let detail = line.split("gave up: ").nth(1).unwrap();
    assert_eq!(detail.chars().count(), 160);
    assert!(detail.ends_with('\u{2026}'));

    let dir = failure_line(&ServeFailure::DirectoryNotPrivate {
        path: hostile("/p"),
        reason: hostile("mode"),
    });
    let line = &dir.lines[0];
    assert!(line.starts_with("The folder /p"), "{line}");
    let advice = "), so the desktop will not use it. Make it yours alone and try again.";
    assert!(line.ends_with(advice), "the advice was cut off: {line}");
    let path = between(line, "The folder ", " is not private to you (");
    let reason = between(line, " is not private to you (", advice);
    assert_eq!(path.chars().count(), 160);
    assert_eq!(reason.chars().count(), 160);
    assert!(reason.starts_with("mode") && reason.ends_with('\u{2026}'));
    // The whole line stays a line: two cut fields and the fixed words.
    assert!(
        line.chars().count() < 160 * 2 + 120,
        "{} chars",
        line.chars().count()
    );
}

#[test]
fn a_version_a_serve_reports_is_cleaned_in_the_line_that_names_it() {
    for serve in [
        ServeState::Running {
            version: hostile("9.9"),
        },
        ServeState::Attached {
            version: hostile("9.9"),
        },
    ] {
        let line = strings::serve_state_label(&serve);
        assert!(!line.chars().any(is_hidden_char), "{line:?}");
        assert!(line.chars().count() < 300);
        assert!(line.contains("9.9"));
    }
}

#[test]
fn a_folder_name_in_the_folder_step_is_clean_and_cut() {
    let mut state = ShellState::new();
    state.apply(Action::AddFolder {
        name: hostile("Docs"),
        path: "/home/o/Docs".into(),
    });
    let serve = ServeState::Starting;
    let v = moment(MomentInput {
        state: &state,
        serve: Some(&serve),
        reads: &Reads::none(),
        ai: None,
    });
    assert_clean(&v);
    let step = v
        .steps
        .iter()
        .find(|s| s.name == words::STEP_FOLDER)
        .unwrap();
    assert_eq!(step.state, StepState::Done);
    assert!(step.note.contains("Docs"));
}
