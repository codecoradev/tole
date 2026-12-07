//! The key step of the setup moments follows what the host reports.

use super::*;
use crate::{Action, AiEvent, AiSetup, ProviderFact};

fn state() -> ShellState {
    let mut s = ShellState::new();
    s.apply(Action::AddFolder {
        name: "Invoices".into(),
        path: "/home/o/Invoices".into(),
    });
    s
}

fn key_step(ai: Option<AiSetup>, serve: Option<&ServeState>) -> Step {
    let state = state();
    let v = moment(MomentInput {
        state: &state,
        serve,
        reads: &Reads::none(),
        ai,
    });
    // A moment with no steps is the ready one: use a stopped serve instead.
    assert!(!v.steps.is_empty(), "{:?}", v.moment);
    v.steps
        .into_iter()
        .find(|s| s.name == words::STEP_KEY)
        .unwrap()
}

const STOPPED: ServeState = ServeState::Stopped;

#[test]
fn each_reported_state_says_its_step_and_only_a_working_key_is_done() {
    let want = [
        (AiSetup::NotSet, StepState::Missing),
        (AiSetup::Saved, StepState::Unknown),
        (AiSetup::Checking, StepState::Waiting),
        (AiSetup::Works, StepState::Done),
        (AiSetup::Refused, StepState::Blocked),
        (AiSetup::Unreachable, StepState::Blocked),
        (AiSetup::Unknown, StepState::Unknown),
    ];
    for (ai, expected) in want {
        let step = key_step(Some(ai), Some(&STOPPED));
        assert_eq!(step.state, expected, "{ai:?}");
        assert_eq!(step.note, crate::strings::ai::setup_note(ai));
        assert_eq!(step.state == StepState::Done, ai == AiSetup::Works);
    }
}

#[test]
fn a_host_that_reports_nothing_leaves_the_key_unknown() {
    let step = key_step(None, Some(&STOPPED));
    assert_eq!(step.state, StepState::Unknown);
    assert_eq!(step.note, words::NOTE_KEY_UNKNOWN);
}

#[test]
fn the_step_follows_the_setup_through_a_whole_check() {
    let mut ai = AiSetup::NotSet;
    let mut seen = Vec::new();
    for event in [
        AiEvent::Saved,
        AiEvent::CheckStarted,
        AiEvent::ServeUsesKey,
        AiEvent::Provider(ProviderFact::HttpStatus(401)),
        AiEvent::Provider(ProviderFact::Accepted),
    ] {
        ai = ai.apply(event);
        seen.push(key_step(Some(ai), Some(&STOPPED)).state);
    }
    assert_eq!(
        seen,
        [
            StepState::Unknown,
            StepState::Waiting,
            StepState::Unknown,
            StepState::Blocked,
            StepState::Done
        ]
    );
}

#[test]
fn what_the_host_reports_does_not_change_the_other_steps() {
    let state = state();
    let stopped = ServeState::Stopped;
    let build = |ai| {
        moment(MomentInput {
            state: &state,
            serve: Some(&stopped),
            reads: &Reads::none(),
            ai,
        })
    };
    let (a, b) = (build(None), build(Some(AiSetup::Works)));
    assert_eq!(a.steps[..3], b.steps[..3]);
    assert_eq!(a.title, b.title);
    assert_eq!(a.lines, b.lines);
}
