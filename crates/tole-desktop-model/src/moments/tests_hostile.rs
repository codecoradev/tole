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

#[test]
fn the_last_words_of_a_serve_are_clean_and_cut_on_every_failure_that_carries_them() {
    let failures = [
        ServeFailure::StartFailed {
            detail: hostile("boom"),
        },
        ServeFailure::GaveUp {
            attempts: 3,
            detail: hostile("boom"),
        },
        ServeFailure::DirectoryNotPrivate {
            path: hostile("/p"),
            reason: hostile("mode"),
        },
    ];
    for f in failures {
        let state = ShellState::new();
        let serve = ServeState::Failed(f.clone());
        let v = moment(MomentInput {
            state: &state,
            serve: Some(&serve),
            reads: &Reads::none(),
        });
        assert_eq!(v.moment, Moment::Failed);
        assert_clean(&v);
        // What the owner needs is still in the line: the plain word and the cut.
        let line = &v.lines[0];
        assert!(line.contains("boom") || line.contains("/p"), "{line}");
        assert!(line.contains('\u{2026}'), "a cut is marked: {line}");
        // And the model's advice after the detail survives (a path and a reason
        // come before it).
        assert_eq!(strings::serve_failure_text(&f), *line);
    }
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
