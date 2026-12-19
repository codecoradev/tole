use super::*;
use crate::{Action, Connection};
use std::time::Duration;

fn real() -> ShellState {
    let mut s = ShellState::new();
    s.apply(Action::AddFolder {
        name: "Invoices".into(),
        path: "/home/o/Invoices".into(),
    });
    s
}

fn empty() -> ShellState {
    ShellState::new()
}

fn running() -> ServeState {
    ServeState::Running {
        version: "1.2".into(),
    }
}

fn of(state: &ShellState, serve: Option<&ServeState>, reads: &Reads) -> MomentView {
    moment(MomentInput {
        state,
        serve,
        reads,
        ai: None,
    })
}

fn serve_moment(serve: ServeState) -> MomentView {
    let state = real();
    of(&state, Some(&serve), &Reads::none())
}

#[test]
fn a_window_with_no_serve_is_the_preview_and_claims_nothing() {
    let state = ShellState::placeholder();
    let v = of(&state, None, &Reads::none());
    assert_eq!(v.moment, Moment::Preview);
    assert_eq!(v.title, words::WELCOME);
    assert_eq!(v.tone, Tone::Neutral);
    assert_eq!(v.next, Next::Nothing);
    assert!(!v.has_button());
    let by_name = |n: &str| v.steps.iter().find(|s| s.name == n).unwrap().state;
    assert_eq!(by_name(words::STEP_SERVE), StepState::Unknown);
    assert_eq!(by_name(words::STEP_SIGN_IN), StepState::Unknown);
    assert_eq!(by_name(words::STEP_FOLDER), StepState::Missing);
    assert!(v.steps.iter().all(|s| s.state != StepState::Done));
}

#[test]
fn the_ai_key_is_unknown_while_the_host_reports_nothing() {
    let states = [
        (ShellState::placeholder(), None),
        (real(), Some(ServeState::Starting)),
        (
            real(),
            Some(ServeState::Failed(ServeFailure::CredentialUnavailable)),
        ),
        (empty(), Some(running())),
    ];
    for (state, serve) in states {
        let v = of(&state, serve.as_ref(), &Reads::none());
        let key = v
            .steps
            .iter()
            .find(|s| s.name == words::STEP_KEY)
            .expect("a key step");
        assert_eq!(key.state, StepState::Unknown, "{:?}", v.moment);
        assert_eq!(key.note, words::NOTE_KEY_UNKNOWN);
    }
}

#[test]
fn starting_and_reconnecting_say_so_in_the_supervisors_words_and_offer_nothing() {
    let starting = serve_moment(ServeState::Starting);
    assert_eq!(starting.moment, Moment::Starting);
    assert_eq!(starting.glyph, Glyph::Waiting);
    assert_eq!(
        starting.lines[0],
        strings::serve_state_label(&ServeState::Starting)
    );
    assert_eq!(starting.next, Next::Nothing);

    let again = ServeState::Restarting {
        attempt: 2,
        retry_in: Duration::from_secs(4),
    };
    let v = serve_moment(again.clone());
    assert_eq!(
        v.moment,
        Moment::Reconnecting {
            attempt: 2,
            retry_secs: 4
        }
    );
    assert_eq!(v.glyph, Glyph::Retry);
    assert_eq!(v.lines[0], strings::serve_state_label(&again));
    assert!(v.lines.contains(&words::NOT_CURRENT_NOTE.to_owned()));
    assert_eq!(v.next, Next::Nothing);
    // The serve is not running: the first step waits.
    assert_eq!(v.steps[0].state, StepState::Waiting);
}

#[test]
fn a_stopped_serve_has_no_button_and_says_what_only_the_owner_can_do() {
    let v = serve_moment(ServeState::Stopped);
    assert_eq!(v.moment, Moment::Stopped);
    assert!(!v.has_button());
    assert_eq!(v.next, Next::Words(words::STOPPED_NEXT.to_owned()));
    assert_eq!(v.steps[0].state, StepState::Blocked);
    let stopping = serve_moment(ServeState::Stopping);
    assert_eq!(stopping.moment, Moment::Stopping);
    assert_eq!(stopping.next, Next::Nothing);
}

#[test]
fn a_refused_credential_is_the_sign_in_step_and_offers_restart() {
    let v = serve_moment(ServeState::Failed(ServeFailure::CredentialUnavailable));
    assert_eq!(v.moment, Moment::NotSignedIn);
    assert_eq!(v.glyph, Glyph::Locked);
    assert_eq!(v.tone, Tone::Bad);
    assert_eq!(
        v.next,
        Next::Press {
            action: OwnerAction::RestartServe,
            label: strings::owner_action_label(OwnerAction::RestartServe),
        }
    );
    let step = |n: &str| v.steps.iter().find(|s| s.name == n).unwrap().state;
    assert_eq!(step(words::STEP_SERVE), StepState::Done);
    assert_eq!(step(words::STEP_SIGN_IN), StepState::Blocked);
}

#[test]
fn every_failure_offers_what_the_model_says_and_nothing_else() {
    let failures = [
        ServeFailure::Unsupported,
        ServeFailure::BinaryNotFound,
        ServeFailure::DirectoryNotPrivate {
            path: "/p".into(),
            reason: "mode 755".into(),
        },
        ServeFailure::VersionMismatch {
            found: Some(1),
            expected: 2,
        },
        ServeFailure::NotTole,
        ServeFailure::StartFailed { detail: "x".into() },
        ServeFailure::GaveUp {
            attempts: 6,
            detail: "exit 1".into(),
        },
        ServeFailure::CouldNotStop,
    ];
    for f in failures {
        let serve = ServeState::Failed(f.clone());
        let v = serve_moment(serve.clone());
        assert_eq!(v.moment, Moment::Failed, "{f:?}");
        assert_eq!(v.tone, Tone::Bad);
        assert_eq!(v.lines[0], strings::serve_failure_text(&f));
        match (serve.owner_action(), &v.next) {
            (Some(a), Next::Press { action, label }) => {
                assert_eq!(*action, a);
                assert_eq!(*label, strings::owner_action_label(a));
            }
            (None, Next::Nothing) => {}
            other => panic!("{f:?}: {other:?}"),
        }
    }
}

#[test]
fn a_status_with_no_serve_state_says_only_what_the_status_says() {
    let mut s = real();
    s.apply(Action::SetConnection(Connection {
        target: Target::ThisComputer,
        status: ConnectionStatus::Unreachable,
    }));
    let v = of(&s, None, &Reads::none());
    assert_eq!(v.moment, Moment::Unreachable);
    assert_eq!(v.title, words::UNREACHABLE_TITLE);
    assert_eq!(v.next, Next::Nothing);
    s.apply(Action::SetConnectionStatus(ConnectionStatus::Connecting));
    assert_eq!(of(&s, None, &Reads::none()).moment, Moment::Connecting);
}

#[test]
fn a_remote_target_is_never_ready_and_ignores_the_local_serve() {
    let mut s = real();
    s.apply(Action::SetConnection(Connection {
        target: Target::Remote {
            name: "Office".into(),
        },
        status: ConnectionStatus::Connected,
    }));
    let serve = running();
    let v = of(&s, Some(&serve), &Reads::none());
    assert_eq!(v.moment, Moment::Connecting);
    assert_ne!(v.moment, Moment::Ready);
}

#[test]
fn a_connected_window_with_good_reads_and_a_folder_has_nothing_to_say() {
    let reads = Reads::none()
        .with(ReadSource::Tasks, Read::Current)
        .with(ReadSource::Approvals, Read::Current)
        .with(ReadSource::Automations, Read::Reading)
        .with(ReadSource::SkillsAndTools, Read::NotRead);
    let v = of(&real(), Some(&running()), &reads);
    assert_eq!(v.moment, Moment::Ready);
    assert!(v.title.is_empty() && v.lines.is_empty() && v.steps.is_empty());
    assert_eq!(v.label(), "");
}

#[test]
fn a_connected_window_with_no_folder_says_what_is_missing_and_the_step() {
    let v = of(&empty(), Some(&running()), &Reads::none());
    assert_eq!(v.moment, Moment::NothingConfigured);
    assert_eq!(v.next, Next::Words(words::NOTHING_NEXT.to_owned()));
    let step = |n: &str| v.steps.iter().find(|s| s.name == n).unwrap().state;
    assert_eq!(step(words::STEP_SERVE), StepState::Done);
    assert_eq!(step(words::STEP_SIGN_IN), StepState::Done);
    assert_eq!(step(words::STEP_FOLDER), StepState::Missing);
    // Not a reading nobody made: the key step is still unknown.
    assert_eq!(step(words::STEP_KEY), StepState::Unknown);
}

#[test]
fn a_folder_step_names_the_chosen_folder_and_never_a_sample() {
    let mut s = real();
    s.apply(Action::AddFolder {
        name: "Reports".into(),
        path: "/home/o/Reports".into(),
    });
    let serve = ServeState::Starting;
    let v = of(&s, Some(&serve), &Reads::none());
    let folder = v
        .steps
        .iter()
        .find(|x| x.name == words::STEP_FOLDER)
        .unwrap();
    assert_eq!(folder.state, StepState::Done);
    assert_eq!(folder.note, words::note_folder_done("Reports"));
    let preview = of(&ShellState::placeholder(), None, &Reads::none());
    let folder = preview
        .steps
        .iter()
        .find(|x| x.name == words::STEP_FOLDER)
        .unwrap();
    assert_eq!(folder.state, StepState::Missing);
    assert_eq!(folder.note, words::NOTE_FOLDER_SAMPLE);
}

#[test]
fn only_a_list_that_failed_is_stale_one_in_part_or_still_loading_is_not() {
    let reads = Reads::none()
        .with(ReadSource::Tasks, Read::Partial)
        .with(ReadSource::Approvals, Read::Failed)
        .with(ReadSource::Automations, Read::Reading)
        .with(ReadSource::SkillsAndTools, Read::NotRead);
    let v = of(&real(), Some(&running()), &reads);
    assert_eq!(
        v.moment,
        Moment::Stale {
            failed: vec![ReadSource::Approvals],
        }
    );
    // The partial read is still known to the model, and says nothing here.
    assert_eq!(reads.of(Read::Partial), [ReadSource::Tasks]);
    assert_eq!(v.glyph, Glyph::Warning);
    assert!(v.steps.is_empty());
    assert_eq!(
        v.lines[0],
        format!("{}Approvals", words::STALE_FAILED_PREFIX)
    );
    assert_eq!(
        v.lines.len(),
        2,
        "the failed lists and the note, no partial line"
    );
    assert_eq!(v.lines[1], words::STALE_NOTE);
    assert!(!v.lines.iter().any(|l| l.contains("Tasks")));
    // A partial read alone, however many lists, is not stale.
    let partial = Reads::none()
        .with(ReadSource::Tasks, Read::Partial)
        .with(ReadSource::Automations, Read::Partial);
    assert_eq!(
        of(&real(), Some(&running()), &partial).moment,
        Moment::Ready
    );
    // Reading and not read are not stale: nothing failed.
    let quiet = Reads::none()
        .with(ReadSource::Automations, Read::Reading)
        .with(ReadSource::SkillsAndTools, Read::NotRead);
    assert_eq!(of(&real(), Some(&running()), &quiet).moment, Moment::Ready);
}

#[test]
fn stale_reads_do_not_hide_a_serve_that_is_down() {
    let reads = Reads::none().with(ReadSource::Tasks, Read::Failed);
    let v = of(&real(), Some(&ServeState::Stopped), &reads);
    assert_eq!(v.moment, Moment::Stopped);
}

#[test]
fn the_loads_of_the_pages_map_to_reads_and_a_second_report_replaces_the_first() {
    assert_eq!(Read::from(&Load::Idle), Read::NotRead);
    assert_eq!(Read::from(&Load::Loading), Read::Reading);
    assert_eq!(Read::from(&Load::Ready), Read::Current);
    assert_eq!(Read::from(&Load::Failed("x".into())), Read::Failed);
    assert_eq!(Read::from(IndexLoad::Unknown), Read::NotRead);
    assert_eq!(Read::from(IndexLoad::Ready), Read::Current);
    assert_eq!(Read::from(IndexLoad::Partial), Read::Partial);
    assert_eq!(Read::from(IndexLoad::Unreachable), Read::Failed);
    let r = Reads::none()
        .with(ReadSource::Tasks, Read::Failed)
        .with(ReadSource::Tasks, Read::Current);
    assert!(r.of(Read::Failed).is_empty());
    assert_eq!(r.of(Read::Current), vec![ReadSource::Tasks]);
}

#[test]
fn a_press_is_offered_only_where_the_serve_has_an_owner_action_and_only_once_per_view() {
    // The only controls a moment can add to the keyboard order: one button.
    let states = [
        ServeState::Starting,
        ServeState::Stopped,
        ServeState::Failed(ServeFailure::NotTole),
        ServeState::Failed(ServeFailure::BinaryNotFound),
        ServeState::Failed(ServeFailure::CredentialUnavailable),
    ];
    for s in states {
        let v = serve_moment(s.clone());
        assert_eq!(v.has_button(), s.owner_action().is_some(), "{s:?}");
    }
}

#[test]
fn every_moment_has_a_title_a_label_and_a_mark_apart_from_colour() {
    let reads_bad = Reads::none().with(ReadSource::Tasks, Read::Failed);
    let cases: Vec<MomentView> = vec![
        of(&ShellState::placeholder(), None, &Reads::none()),
        serve_moment(ServeState::Starting),
        serve_moment(ServeState::Restarting {
            attempt: 1,
            retry_in: Duration::from_secs(1),
        }),
        serve_moment(ServeState::Stopping),
        serve_moment(ServeState::Stopped),
        serve_moment(ServeState::Failed(ServeFailure::CredentialUnavailable)),
        serve_moment(ServeState::Failed(ServeFailure::CouldNotStop)),
        of(&real(), Some(&running()), &reads_bad),
        of(&empty(), Some(&running()), &Reads::none()),
    ];
    for v in cases {
        assert!(!v.title.is_empty(), "{:?}", v.moment);
        assert!(!v.lines.is_empty(), "{:?}", v.moment);
        assert!(v.label().starts_with(&v.title));
        for step in &v.steps {
            // A step's state is a word a reader hears, not only a colour.
            assert!(step
                .label()
                .contains(strings::moments::step_state_label(step.state)));
        }
    }
}

fn serve_note(serve: &ServeState) -> (StepState, String) {
    let v = serve_moment(serve.clone());
    let step = v.steps.iter().find(|s| s.name == words::STEP_SERVE);
    let step = step.unwrap_or_else(|| panic!("no serve step for {serve:?}"));
    (step.state, step.note.clone())
}

#[test]
fn the_serve_step_says_only_what_is_known_for_every_state_of_the_serve() {
    use StepState::*;
    let cases: Vec<(ServeState, StepState, &str)> = vec![
        (ServeState::Starting, Waiting, "Starting."),
        (
            ServeState::Restarting {
                attempt: 1,
                retry_in: Duration::from_secs(2),
            },
            Waiting,
            "Stopped. Starting it again.",
        ),
        (ServeState::Stopping, Waiting, "Being stopped."),
        (ServeState::Stopped, Blocked, "Not running."),
        (
            ServeState::Failed(ServeFailure::CredentialUnavailable),
            Done,
            "Running.",
        ),
    ];
    for (serve, state, note) in cases {
        assert_eq!(serve_note(&serve), (state, note.to_owned()), "{serve:?}");
    }
}

#[test]
fn only_a_stopped_serve_is_not_running_and_each_failure_says_what_it_knows() {
    use StepState::*;
    let cases: Vec<(ServeFailure, StepState, &str)> = vec![
        (
            ServeFailure::Unsupported,
            Blocked,
            "The desktop cannot run it on this computer yet.",
        ),
        (
            ServeFailure::BinaryNotFound,
            Blocked,
            "The tole program was not found.",
        ),
        (
            ServeFailure::DirectoryNotPrivate {
                path: "/p".into(),
                reason: "r".into(),
            },
            Blocked,
            "Not used: its folder is not private.",
        ),
        (
            ServeFailure::VersionMismatch {
                found: None,
                expected: 2,
            },
            Blocked,
            "A Tole answers, but not one this desktop can use.",
        ),
        (
            ServeFailure::NotTole,
            Blocked,
            "Something answers that is not Tole.",
        ),
        (
            ServeFailure::StartFailed { detail: "x".into() },
            Blocked,
            "It did not start.",
        ),
        (
            ServeFailure::GaveUp {
                attempts: 3,
                detail: "x".into(),
            },
            Blocked,
            "It kept stopping.",
        ),
        // It may still run: the window does not know.
        (
            ServeFailure::CouldNotStop,
            Unknown,
            "It may still be running.",
        ),
    ];
    for (failure, state, note) in cases {
        let serve = ServeState::Failed(failure.clone());
        assert_eq!(serve_note(&serve), (state, note.to_owned()), "{failure:?}");
        assert_ne!(note, words::NOTE_SERVE_STOPPED, "{failure:?}");
    }
}

#[test]
fn a_failed_link_with_no_state_is_unknown_and_never_not_running() {
    let mut s = real();
    s.apply(Action::SetConnection(Connection {
        target: Target::ThisComputer,
        status: ConnectionStatus::Unreachable,
    }));
    let v = of(&s, None, &Reads::none());
    let step = &v.steps[0];
    assert_eq!(step.state, StepState::Unknown);
    assert_eq!(step.note, "The window cannot reach it right now.");
    s.apply(Action::SetConnectionStatus(ConnectionStatus::Connecting));
    let v = of(&s, None, &Reads::none());
    assert_eq!(v.steps[0].note, "Connecting.");
    assert_eq!(v.steps[0].state, StepState::Waiting);
}
