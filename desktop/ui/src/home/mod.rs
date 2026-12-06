//! The home page (board S2): the title, the folder to work in, the composer
//! where the first message is written, and the starter cards.
//!
//! A ui module: every rule is the model's (`tole_desktop_model::home_compose`:
//! what a start carries, when the cards are offered, what the button is, which
//! controls Tab visits) and every word is from `strings::home`. What this keeps
//! is what a window keeps: the box ([`HomeUi`]) and the press of Start for the
//! host to take ([`Start`], [`ShellModel::take_start`]), as the shell's other
//! presses are recorded.
//!
//! Start takes the words out of the box and holds them while the host makes the
//! task, so a second press cannot make a second task. The host answers with
//! [`ShellModel::start_failed`] (the words come back into the box, with what was
//! typed since, and the page says why in the model's words) or
//! [`ShellModel::start_succeeded`] (the words go into the new task's own
//! composer and are sent when it can take them). Words are never in both places
//! and never in neither.
//!
//! Not drawn, because nothing behind them exists yet: the paperclip (the first
//! message carries no image), the "Care" level, "Pick up where you left off"
//! and "Coming up" (the app has no session index and no schedule feed for the
//! home page).

mod composer;
mod fixtures;
mod page;
mod presses;
pub mod scenes;
mod starters;

use rune::TextEdit;
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::FolderId;

pub use page::home;

/// What the box and the held words of the home page are.
#[derive(Debug, Clone, Default)]
pub struct HomeUi {
    /// The box where the first message is written.
    pub words: TextEdit,
    /// Set while the host makes a task: the words that were taken out of the
    /// box for it (`None` inside: the box was blank).
    held: Option<Option<String>>,
    /// The press of Start the host has not taken.
    request: Option<Start>,
    /// The problem a start ended in ([`ShellModel::start_failed`]): it stays
    /// until the next press of Start or until its cause is gone, whatever the
    /// app says of it later ([`ShellModel::settle_start_problem`]).
    failed: Option<StartProblem>,
}

impl HomeUi {
    /// Whether a task is being made: Start is not a control until the host
    /// has answered.
    pub fn starting(&self) -> bool {
        self.held.is_some()
    }
}

/// The owner's press of Start, as the host takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// The folder that was selected when it was pressed (`None`: the serve's
    /// own workspace).
    pub folder: Option<FolderId>,
    /// The first message, cut of its trailing blanks; `None` when the box was
    /// blank (an empty task is opened, and its own box takes the message).
    pub words: Option<String>,
}
