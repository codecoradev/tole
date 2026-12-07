//! Words of the first-setup and recovery moments (boards S1, S11 and S12 of
//! docs/design/desktop, issue #1037): what the window says when Tole is not
//! there, is coming back, cannot be signed in to, or is partly unread. Wording
//! is a draft, as in the rest of [`crate::strings`].
//!
//! Every line says only what the window knows. Where it cannot know (whether
//! an AI service key is saved, how the lists looked before the connection
//! went), the line says so instead of a guess.

use crate::moments::{ReadSource, StepState};
use crate::ServeFailure;

/// The title of the first moments (board S1): a window with no Tole behind it,
/// and a Tole with no working folder.
pub const WELCOME: &str = "Welcome to Tole";
/// The window is the preview: no serve feeds it.
pub const PREVIEW_LINE: &str =
    "This window is a preview. No Tole is running behind it, so the folders and tasks you see are samples.";
/// Under a preview: nothing can be pressed.
pub const PREVIEW_NOTE: &str = "Nothing here can be pressed until Tole is connected.";

/// The serve is being found or started.
pub const STARTING_TITLE: &str = "Starting Tole";
pub const STARTING_NOTE: &str = "Nothing to do yet. This page changes by itself when Tole answers.";
/// A connection that is on its way and has no better word for it (no state of
/// the local serve behind it, a remote target).
pub const CONNECTING_TITLE: &str = "Connecting to Tole";
pub const CONNECTING_LINE: &str = "The window is connecting to Tole.";

/// The serve stopped and the desktop starts it again.
pub const RECONNECTING_TITLE: &str = "Tole stopped";
/// The second line of the Reconnecting card only, which is drawn above a page
/// that stays: its rows are the last known ones. The moments that take the
/// page have no other page on screen, so they never say this.
pub const NOT_CURRENT_NOTE: &str =
    "What the other pages show may not be current until Tole is back.";

pub const STOPPING_TITLE: &str = "Stopping Tole";
pub const STOPPING_LINE: &str = "Tole is being stopped.";
pub const STOPPED_TITLE: &str = "Tole is stopped";
pub const STOPPED_LINE: &str = "Tole is not running, so nothing here is current.";
/// The one step for a stopped Tole: the window has no button for it.
pub const STOPPED_NEXT: &str = "Close this window and open it again to try starting Tole.";

/// The desktop has no credential this Tole accepts (the token was refused, or
/// there is none to send).
pub const NOT_SIGNED_IN_TITLE: &str = "The desktop cannot sign in to Tole";
/// Another failure of the serve (its words follow).
pub const FAILED_TITLE: &str = "Tole cannot be used";
/// No state of the serve, and the status says it cannot be reached.
pub const UNREACHABLE_TITLE: &str = "Tole is not reachable";
pub const UNREACHABLE_LINE: &str = "The window cannot reach Tole right now.";

/// Connected, but the last read of some lists failed.
pub const STALE_TITLE: &str = "Some of what you see may be out of date";
/// What a failed read means for the page, and no more: a page may say nothing
/// of its own about it (the Tasks list, read in no way, draws nothing).
pub const STALE_NOTE: &str = "Those pages may show old information, or nothing.";
/// The words before the pages whose last read failed.
pub const STALE_FAILED_PREFIX: &str = "Could not be read just now: ";

/// Tole runs and no working folder is set.
pub const NOTHING_TITLE: &str = WELCOME;
pub const NOTHING_LINE: &str = "Tole is running, but no working folder is set yet.";
/// The one step: the app works in the folder it was started in.
pub const NOTHING_NEXT: &str = "Start the desktop from the folder you want Tole to work in.";

/// The checklist's name for a reader.
pub const STEPS_LABEL: &str = "Setup steps";

pub const STEP_SERVE: &str = "Tole in the background";
pub const STEP_SIGN_IN: &str = "Signing in to it";
pub const STEP_FOLDER: &str = "A working folder";
pub const STEP_KEY: &str = "Your AI service key";

/// The state of a step in words: never by colour alone.
pub fn step_state_label(state: StepState) -> &'static str {
    match state {
        StepState::Done => "Done",
        StepState::Waiting => "Waiting",
        StepState::Blocked => "Needs attention",
        StepState::Missing => "Not set",
        StepState::Unknown => "Unknown",
    }
}

pub const NOTE_SERVE_RUNNING: &str = "Running.";
pub const NOTE_SERVE_STARTING: &str = "Starting.";
pub const NOTE_SERVE_CONNECTING: &str = "Connecting.";
pub const NOTE_SERVE_RESTARTING: &str = "Stopped. Starting it again.";
pub const NOTE_SERVE_STOPPING: &str = "Being stopped.";
/// Only for a Tole the desktop stopped (or never started): nothing runs.
pub const NOTE_SERVE_STOPPED: &str = "Not running.";
/// A failed link with no state behind it: whether Tole runs is not known.
pub const NOTE_SERVE_UNREACHABLE: &str = "The window cannot reach it right now.";
pub const NOTE_SERVE_NONE: &str = "No Tole is behind this window.";

/// What a failure of the serve says about whether Tole runs, for the first
/// step. Only some failures mean nothing runs: a version mismatch or another
/// program answers, and a stop that failed may have left it running.
pub fn note_serve_failure(failure: &ServeFailure) -> &'static str {
    match failure {
        ServeFailure::Unsupported => "The desktop cannot run it on this computer yet.",
        ServeFailure::BinaryNotFound => "The tole program was not found.",
        ServeFailure::DirectoryNotPrivate { .. } => "Not used: its folder is not private.",
        ServeFailure::VersionMismatch { .. } => "A Tole answers, but not one this desktop can use.",
        ServeFailure::CredentialUnavailable => NOTE_SERVE_RUNNING,
        ServeFailure::NotTole => "Something answers that is not Tole.",
        ServeFailure::StartFailed { .. } => "It did not start.",
        ServeFailure::GaveUp { .. } => "It kept stopping.",
        ServeFailure::CouldNotStop => "It may still be running.",
    }
}
pub const NOTE_SIGN_IN_DONE: &str = "Signed in.";
pub const NOTE_SIGN_IN_REFUSED: &str = "This Tole did not accept the desktop's credential.";
pub const NOTE_SIGN_IN_NOT_TRIED: &str = "Not checked.";
pub const NOTE_FOLDER_MISSING: &str = "No working folder is set.";
pub const NOTE_FOLDER_SAMPLE: &str = "Only sample folders are shown.";
pub const NOTE_KEY_UNKNOWN: &str = "This window cannot read whether a key is saved.";

/// The note of the key step for what the host reported.
pub fn note_key(setup: crate::AiSetup) -> &'static str {
    super::ai::setup_note(setup)
}

/// The note of a folder step that is done.
pub fn note_folder_done(name: &str) -> String {
    format!("Working in {name}.")
}

/// What a reader hears for a step: its name, its state and its note.
pub fn step_label(name: &str, state: StepState, note: &str) -> String {
    format!("{name}: {}. {note}", step_state_label(state))
}

/// The page a read belongs to, in the words of its sidebar section.
pub fn read_source_label(source: ReadSource) -> &'static str {
    match source {
        ReadSource::Tasks => "Tasks",
        ReadSource::Approvals => "Approvals",
        ReadSource::Automations => "Automations",
        ReadSource::SkillsAndTools => "Skills and tools",
    }
}

/// The moment as one phrase for a reader: its title, then its first line.
pub fn moment_label(title: &str, first_line: Option<&str>) -> String {
    match first_line {
        Some(line) => format!("{title}. {line}"),
        None => title.to_owned(),
    }
}
