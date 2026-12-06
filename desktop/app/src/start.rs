//! A start from the home page, from the press to the task being open.
//!
//! "Start" is the owner's one press, and the app makes the task off the
//! window's thread: `Source::new_task` returns at once and the session
//! shows in `Source::open_tasks` when the serve made it, or
//! `Source::new_task_problem` says it did not. [`Starting`] is what the host
//! keeps between the two: the tasks that were open before, so the one that
//! appears is known as the one this start made (a task the owner opens from the
//! sidebar meanwhile is added to them by [`Starting::opened`]).
//!
//! The words the owner wrote are the model's (`ShellModel::request_start` took
//! them out of the box and holds them): a refusal, a failure and an app that is
//! gone each end in `ShellModel::start_failed`, which gives them back into the
//! box and says why; the task that appeared ends in
//! `ShellModel::start_succeeded`, which hands them to its own composer. Either
//! way a start ends once, so one press makes one task and its words are in one
//! place.

use tole_desktop::ui::Source;
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::task::is_session_id;
use tole_rune_ui::ShellModel;

/// How a look at the app found a start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The app has not answered, or the task page does not have the task yet.
    Waiting,
    /// The serve could not make the task: the words are back in the box.
    Failed,
    /// The task is open and has the words in its composer.
    Started,
}

/// A start the app has been asked for and has not answered yet.
#[derive(Debug)]
pub struct Starting {
    /// The tasks that were open before the call, and those the owner opened
    /// since: the one that is not among them is this start's.
    known: Vec<String>,
}

impl Starting {
    /// Ask the app for a task in `folder` (the serve's workspace when `None`).
    /// `None` when the app refused at once: the model has the words back and
    /// the page says why.
    pub fn begin(
        source: &dyn Source,
        shell: &mut ShellModel,
        folder: Option<&str>,
    ) -> Option<Self> {
        let known = source.open_tasks();
        source.new_task(folder);
        match source.new_task_problem() {
            Some(problem) => {
                shell.start_failed(problem);
                None
            }
            None => Some(Starting { known }),
        }
    }

    /// The owner opened the existing task `id` while this start is out: it is
    /// not the task this start makes.
    pub fn opened(&mut self, id: &str) {
        self.known.push(id.to_owned());
    }

    /// Look at the app: the start ended when the serve could not make the task
    /// (the words are back) or the task is open (its composer has the words).
    /// A task the page does not have yet is asked again on the next pump.
    pub fn poll(&self, source: &dyn Source, shell: &mut ShellModel) -> Outcome {
        if let Some(problem) = source.new_task_problem() {
            shell.start_failed(problem);
            return Outcome::Failed;
        }
        let made = source
            .open_tasks()
            .into_iter()
            .find(|id| !self.known.contains(id));
        match made {
            // The backend opens only ids the serve's own rule allows; one that
            // is not never becomes a tab, so the start must not wait for it.
            Some(id) if !is_session_id(&id) => {
                shell.start_failed(StartProblem::Other);
                Outcome::Failed
            }
            Some(id) if shell.start_succeeded(&id) => Outcome::Started,
            _ => Outcome::Waiting,
        }
    }
}

/// The app is gone (it ended, or never ran): the start cannot end any other
/// way, and its words come back.
pub fn abandon(shell: &mut ShellModel) {
    shell.start_failed(StartProblem::NotReady);
}
