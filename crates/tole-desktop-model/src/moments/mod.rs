//! The first-setup and recovery moments (boards S1, S11 and S12, issue #1037):
//! what the window can honestly say when Tole is not there yet, is coming
//! back, cannot be signed in to, or is only partly read, and the one next step
//! it offers.
//!
//! A moment is a pure function of what the window already knows: the shell's
//! connection (`ShellState`), the supervisor's [`ServeState`] when there is
//! one, and how each list was last read ([`Reads`]). It asks nothing of the
//! serve and adds no route. Where the window cannot know something (whether
//! an AI service key is saved, how a list looked before the connection went)
//! the moment says "unknown" and never guesses. The host reports the key as an
//! [`AiSetup`] in [`MomentInput::ai`]; until it does the step is unknown.
//!
//! - [`moment`] makes the [`MomentView`] for an input; [`Moment::Ready`] means
//!   there is nothing to say and the window draws its page.
//! - A view carries a title, lines, a checklist of [`Step`]s (the board's
//!   setup steps, each with its state in words), a [`Glyph`] and a
//!   [`Tone`](crate::tokens::Tone) (so the state is never colour alone) and
//!   one [`Next`]: a button the owner can press, words for a step only the
//!   owner can take, or nothing.
//! - Every text that came from outside (a serve's last words, a path, a folder
//!   name) is cleaned and cut here, and is never an element key.

mod steps;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_ai;
#[cfg(test)]
mod tests_hostile;

use crate::strings::{self, moments as words};
use crate::tokens::Tone;
use crate::{
    AiSetup, ConnectionStatus, IndexLoad, Load, OwnerAction, ServeFailure, ServeState, ShellState,
    Target,
};

pub use steps::{Step, StepState};

/// The lists whose last read a moment can say something about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadSource {
    Tasks,
    Approvals,
    Automations,
    SkillsAndTools,
}

/// How one list was last read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// Not asked yet: nothing is known, and nothing is claimed.
    NotRead,
    /// The first read is on its way.
    Reading,
    /// Read whole and current.
    Current,
    /// Read in part: the rows are real, more may exist.
    Partial,
    /// The last read failed: whatever the page shows may be old.
    Failed,
}

impl From<&Load> for Read {
    fn from(load: &Load) -> Read {
        match load {
            Load::Idle => Read::NotRead,
            Load::Loading => Read::Reading,
            Load::Ready => Read::Current,
            Load::Failed(_) => Read::Failed,
        }
    }
}

impl From<IndexLoad> for Read {
    fn from(load: IndexLoad) -> Read {
        match load {
            IndexLoad::Unknown => Read::NotRead,
            IndexLoad::Ready => Read::Current,
            IndexLoad::Partial => Read::Partial,
            IndexLoad::Unreachable => Read::Failed,
        }
    }
}

/// How each list was last read. A source the host did not report is not in it
/// and is never taken for a good or a bad read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reads(Vec<(ReadSource, Read)>);

impl Reads {
    /// No read reported.
    pub fn none() -> Reads {
        Reads::default()
    }

    /// `source` was last read as `read` (a second report of a source replaces
    /// the first).
    pub fn with(mut self, source: ReadSource, read: Read) -> Reads {
        self.0.retain(|(s, _)| *s != source);
        self.0.push((source, read));
        self
    }

    /// The sources whose last read was `read`, in the order of
    /// [`ReadSource`]'s variants.
    pub fn of(&self, read: Read) -> Vec<ReadSource> {
        [
            ReadSource::Tasks,
            ReadSource::Approvals,
            ReadSource::Automations,
            ReadSource::SkillsAndTools,
        ]
        .into_iter()
        .filter(|s| self.0.iter().any(|(t, r)| t == s && *r == read))
        .collect()
    }
}

/// Which moment the window is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moment {
    /// No serve feeds the window: the folders and tasks are samples.
    Preview,
    /// The desktop is finding or starting Tole.
    Starting,
    /// A connection is on its way and the window knows no more than that.
    Connecting,
    /// Tole stopped and the desktop starts it again.
    Reconnecting { attempt: u32, retry_secs: u64 },
    /// The desktop is stopping Tole.
    Stopping,
    /// Tole is stopped.
    Stopped,
    /// A Tole answers and the desktop has no credential it accepts.
    NotSignedIn,
    /// Another failure of the serve.
    Failed,
    /// The status says Tole cannot be reached, with no state to say why.
    Unreachable,
    /// Connected, and some list was not read (or not read whole).
    Stale {
        failed: Vec<ReadSource>,
        partial: Vec<ReadSource>,
    },
    /// Connected, and no working folder is set.
    NothingConfigured,
    /// Nothing to say.
    Ready,
}

/// The mark drawn beside a moment's title, so that its state is also a shape
/// and a word and never colour alone. The view maps each to an icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Info,
    Waiting,
    Retry,
    Locked,
    Warning,
}

/// The one thing the window offers next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// A button the owner can press; the host takes the press as
    /// [`OwnerAction`] (the same one the notice's button is).
    Press {
        action: OwnerAction,
        label: &'static str,
    },
    /// A step only the owner can take, in words. There is no button for it.
    Words(String),
    /// Nothing to press and nothing to do but wait or read.
    Nothing,
}

/// What a moment says, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MomentView {
    pub moment: Moment,
    pub glyph: Glyph,
    pub tone: Tone,
    pub title: String,
    pub lines: Vec<String>,
    /// The setup steps of the board; empty for a moment that is not about
    /// setup.
    pub steps: Vec<Step>,
    pub next: Next,
}

impl MomentView {
    /// One phrase for a reader: the title, then the first line.
    pub fn label(&self) -> String {
        words::moment_label(&self.title, self.lines.first().map(String::as_str))
    }

    /// Whether the view has a button (the only control it can add to the
    /// keyboard order).
    pub fn has_button(&self) -> bool {
        matches!(self.next, Next::Press { .. })
    }
}

/// What a moment is made from.
#[derive(Debug, Clone, Copy)]
pub struct MomentInput<'a> {
    pub state: &'a ShellState,
    /// What the supervisor of the local serve reports, when a host has one.
    pub serve: Option<&'a ServeState>,
    pub reads: &'a Reads,
    /// What the host knows of the owner's AI service key. `None` when the host
    /// reports none: the step then says it is unknown, and never a guess.
    pub ai: Option<AiSetup>,
}

/// The moment of `input`, in this order: a problem with Tole itself, then a
/// connection that is not there yet, then lists that are not current, then a
/// folder that is not set, then nothing to say.
///
/// [`Moment::Ready`] is only as far as the reads that exist say so: a source
/// the host never reported ([`Reads::none`]) does not count against it, and a
/// list that is still being read or was not asked for is neither current nor
/// stale. Only a read that failed, or came in part, makes a moment `Stale`.
pub fn moment(input: MomentInput<'_>) -> MomentView {
    let state = input.state;
    // The supervisor's state is about the serve on this computer: for a remote
    // target only the clamped status is known.
    let serve = input
        .serve
        .filter(|_| state.connection.target == Target::ThisComputer);
    let status = state
        .connection
        .target
        .clamp(serve.map_or(state.connection.status, ServeState::connection_status));
    let kind = match (serve, status) {
        (Some(serve), _) if !serve.is_ready() => of_serve(serve),
        (None, ConnectionStatus::Preview) => Moment::Preview,
        (None, ConnectionStatus::Connecting) => Moment::Connecting,
        (None, ConnectionStatus::Unreachable) => Moment::Unreachable,
        (_, ConnectionStatus::Connected) => connected(state, input.reads),
        // A ready serve under a remote target that is not connected.
        (Some(_), _) => Moment::Connecting,
    };
    view(kind, input, serve)
}

fn of_serve(serve: &ServeState) -> Moment {
    match serve {
        ServeState::Starting => Moment::Starting,
        ServeState::Restarting { attempt, retry_in } => Moment::Reconnecting {
            attempt: *attempt,
            retry_secs: retry_in.as_secs().max(1),
        },
        ServeState::Stopping => Moment::Stopping,
        ServeState::Stopped => Moment::Stopped,
        ServeState::Failed(ServeFailure::CredentialUnavailable) => Moment::NotSignedIn,
        ServeState::Failed(_) => Moment::Failed,
        ServeState::Attached { .. } | ServeState::Running { .. } => Moment::Ready,
    }
}

fn connected(state: &ShellState, reads: &Reads) -> Moment {
    let (failed, partial) = (reads.of(Read::Failed), reads.of(Read::Partial));
    if !failed.is_empty() || !partial.is_empty() {
        Moment::Stale { failed, partial }
    } else if steps::real_folders(state) == 0 {
        Moment::NothingConfigured
    } else {
        Moment::Ready
    }
}

/// The mark and the tone of a moment. A preview claims nothing and a wait is
/// not a failure; only a refusal or a failure is `Bad`.
fn marks(kind: &Moment) -> (Glyph, Tone) {
    match kind {
        Moment::Preview | Moment::Ready => (Glyph::Info, Tone::Neutral),
        Moment::Starting | Moment::Connecting | Moment::Stopping => {
            (Glyph::Waiting, Tone::Attention)
        }
        Moment::Reconnecting { .. } => (Glyph::Retry, Tone::Attention),
        Moment::Stopped | Moment::NothingConfigured => (Glyph::Info, Tone::Neutral),
        Moment::Stale { .. } => (Glyph::Warning, Tone::Attention),
        Moment::NotSignedIn => (Glyph::Locked, Tone::Bad),
        Moment::Failed | Moment::Unreachable => (Glyph::Warning, Tone::Bad),
    }
}

fn pages(sources: &[ReadSource]) -> String {
    let names: Vec<&str> = sources
        .iter()
        .map(|s| words::read_source_label(*s))
        .collect();
    names.join(", ")
}

fn view(kind: Moment, input: MomentInput<'_>, serve: Option<&ServeState>) -> MomentView {
    let (glyph, tone) = marks(&kind);
    let said = |s: &str| s.to_owned();
    // What the supervisor says, in the model's own words.
    let serve_line = serve.map(strings::serve_state_label).unwrap_or_default();
    let (title, lines, next): (&str, Vec<String>, Next) = match &kind {
        Moment::Preview => (
            words::WELCOME,
            vec![said(words::PREVIEW_LINE), said(words::PREVIEW_NOTE)],
            Next::Nothing,
        ),
        Moment::Starting => (
            words::STARTING_TITLE,
            vec![serve_line, said(words::STARTING_NOTE)],
            Next::Nothing,
        ),
        Moment::Connecting => (
            words::CONNECTING_TITLE,
            vec![said(words::CONNECTING_LINE)],
            Next::Nothing,
        ),
        Moment::Reconnecting { .. } => (
            words::RECONNECTING_TITLE,
            vec![serve_line, said(words::NOT_CURRENT_NOTE)],
            Next::Nothing,
        ),
        Moment::Stopping => (
            words::STOPPING_TITLE,
            vec![said(words::STOPPING_LINE), said(words::NOT_CURRENT_NOTE)],
            Next::Nothing,
        ),
        Moment::Stopped => (
            words::STOPPED_TITLE,
            vec![said(words::STOPPED_LINE)],
            Next::Words(said(words::STOPPED_NEXT)),
        ),
        Moment::NotSignedIn => (words::NOT_SIGNED_IN_TITLE, vec![serve_line], press(serve)),
        Moment::Failed => (
            words::FAILED_TITLE,
            vec![serve_line, said(words::NOT_CURRENT_NOTE)],
            press(serve),
        ),
        Moment::Unreachable => (
            words::UNREACHABLE_TITLE,
            vec![said(words::UNREACHABLE_LINE), said(words::NOT_CURRENT_NOTE)],
            Next::Nothing,
        ),
        Moment::Stale { failed, partial } => {
            let mut lines = Vec::new();
            if !failed.is_empty() {
                lines.push(format!("{}{}", words::STALE_FAILED_PREFIX, pages(failed)));
            }
            if !partial.is_empty() {
                lines.push(format!("{}{}", words::STALE_PARTIAL_PREFIX, pages(partial)));
            }
            lines.push(said(words::STALE_NOTE));
            (words::STALE_TITLE, lines, Next::Nothing)
        }
        Moment::NothingConfigured => (
            words::NOTHING_TITLE,
            vec![said(words::NOTHING_LINE)],
            Next::Words(said(words::NOTHING_NEXT)),
        ),
        Moment::Ready => ("", vec![], Next::Nothing),
    };
    MomentView {
        steps: steps::steps(&kind, input.state, serve, input.ai),
        moment: kind,
        glyph,
        tone,
        title: title.to_owned(),
        lines,
        next,
    }
}

/// The button the serve's state calls for, if it calls for one.
fn press(serve: Option<&ServeState>) -> Next {
    match serve.and_then(ServeState::owner_action) {
        Some(action) => Next::Press {
            action,
            label: strings::owner_action_label(action),
        },
        None => Next::Nothing,
    }
}
