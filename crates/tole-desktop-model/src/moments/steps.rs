//! The setup steps of the first moments (board S1): the checklist that says
//! which of Tole, the sign-in, the working folder and the AI service key is
//! done, waiting, needs attention, is not set, or cannot be known here.

use super::Moment;
use crate::strings::moments as words;
use crate::{plain, AiSetup, ServeFailure, ServeState, ShellState};

/// How far a step is. Always drawn with its word
/// ([`words::step_state_label`]) beside the mark, never as colour alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Done,
    Waiting,
    /// Something is wrong and the owner has to look.
    Blocked,
    /// Nothing is set (and nothing is on its way).
    Missing,
    /// The window cannot tell.
    Unknown,
}

/// One line of the checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub name: &'static str,
    pub state: StepState,
    pub note: String,
}

impl Step {
    fn new(name: &'static str, state: StepState, note: impl Into<String>) -> Step {
        Step {
            name,
            state,
            note: note.into(),
        }
    }

    /// What a reader hears for the step.
    pub fn label(&self) -> String {
        words::step_label(self.name, self.state, &self.note)
    }
}

/// How many folders of the owner the shell holds (sample folders are not).
pub(super) fn real_folders(state: &ShellState) -> usize {
    state.folders.iter().filter(|f| !f.sample).count()
}

/// The steps a moment shows; none for a moment that is not about setup.
pub(super) fn steps(
    kind: &Moment,
    state: &ShellState,
    serve: Option<&ServeState>,
    ai: Option<AiSetup>,
) -> Vec<Step> {
    match kind {
        Moment::Stale { .. } | Moment::Ready => return Vec::new(),
        _ => {}
    }
    vec![
        serve_step(kind, serve),
        sign_in_step(kind),
        folder_step(state),
        key_step(ai),
    ]
}

/// The key step says what the host reported. `Done` only for a key the
/// service accepted; a key that is saved but not shown to work, or in use
/// without word from the service, is `Unknown`, and a host that reports
/// nothing leaves it so.
fn key_step(ai: Option<AiSetup>) -> Step {
    let (state, note) = match ai {
        None => (StepState::Unknown, words::NOTE_KEY_UNKNOWN),
        Some(setup) => {
            let state = match setup {
                AiSetup::NotSet => StepState::Missing,
                AiSetup::Checking => StepState::Waiting,
                AiSetup::Works => StepState::Done,
                AiSetup::Refused | AiSetup::Unreachable => StepState::Blocked,
                AiSetup::Saved | AiSetup::Unknown => StepState::Unknown,
            };
            (state, words::note_key(setup))
        }
    };
    Step::new(words::STEP_KEY, state, note)
}

/// The first step says only what the window knows of the serve: a state of the
/// supervisor, or (with none) the status alone.
fn serve_step(kind: &Moment, serve: Option<&ServeState>) -> Step {
    let (state, note) = match (kind, serve) {
        (Moment::Preview, _) => (StepState::Unknown, words::NOTE_SERVE_NONE),
        (Moment::Starting, _) => (StepState::Waiting, words::NOTE_SERVE_STARTING),
        (Moment::Connecting, _) => (StepState::Waiting, words::NOTE_SERVE_CONNECTING),
        (Moment::Reconnecting { .. }, _) => (StepState::Waiting, words::NOTE_SERVE_RESTARTING),
        (Moment::Stopping, _) => (StepState::Waiting, words::NOTE_SERVE_STOPPING),
        (Moment::Stopped, _) => (StepState::Blocked, words::NOTE_SERVE_STOPPED),
        (Moment::Unreachable, _) => (StepState::Unknown, words::NOTE_SERVE_UNREACHABLE),
        (Moment::Failed, Some(ServeState::Failed(ServeFailure::CouldNotStop))) => (
            StepState::Unknown,
            words::note_serve_failure(&ServeFailure::CouldNotStop),
        ),
        (Moment::Failed, Some(ServeState::Failed(f))) => {
            (StepState::Blocked, words::note_serve_failure(f))
        }
        // A failure with no failure behind it cannot be built: say nothing is known.
        (Moment::Failed, _) => (StepState::Unknown, words::NOTE_SERVE_UNREACHABLE),
        // A Tole answers but does not take the sign-in: it runs.
        (Moment::NotSignedIn | Moment::NothingConfigured, _)
        | (Moment::Stale { .. } | Moment::Ready, _) => (StepState::Done, words::NOTE_SERVE_RUNNING),
    };
    Step::new(words::STEP_SERVE, state, note)
}

fn sign_in_step(kind: &Moment) -> Step {
    let (state, note) = match kind {
        Moment::NotSignedIn => (StepState::Blocked, words::NOTE_SIGN_IN_REFUSED),
        Moment::NothingConfigured | Moment::Stale { .. } | Moment::Ready => {
            (StepState::Done, words::NOTE_SIGN_IN_DONE)
        }
        _ => (StepState::Unknown, words::NOTE_SIGN_IN_NOT_TRIED),
    };
    Step::new(words::STEP_SIGN_IN, state, note)
}

fn folder_step(state: &ShellState) -> Step {
    let mine: Vec<_> = state.folders.iter().filter(|f| !f.sample).collect();
    match (mine.first(), state.sample_data()) {
        (Some(first), _) => {
            let chosen = state.selected().filter(|f| !f.sample).unwrap_or(first);
            let name = plain::printable(&chosen.name, 60);
            Step::new(
                words::STEP_FOLDER,
                StepState::Done,
                words::note_folder_done(&name),
            )
        }
        (None, true) => Step::new(
            words::STEP_FOLDER,
            StepState::Missing,
            words::NOTE_FOLDER_SAMPLE,
        ),
        (None, false) => Step::new(
            words::STEP_FOLDER,
            StepState::Missing,
            words::NOTE_FOLDER_MISSING,
        ),
    }
}
