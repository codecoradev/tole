//! The presses of the home page, on the shell model, and the host's answers.

use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::{first_words, restore_words, start_button, starter_words, StartButton};

use super::Start;
use crate::model::ShellModel;

impl ShellModel {
    /// Start was pressed (or Enter in the box) with the folder selected now:
    /// the words leave the box and are held while the host makes the task. A
    /// press while Start is not a control (not connected, a task being made)
    /// does nothing.
    pub fn request_start(&mut self) {
        let can_start = self.state.home().can_start;
        if start_button(can_start, self.home.starting()) != StartButton::Ready {
            return;
        }
        // A retry starts clean: the problem of the last try is not said again
        // beside the note that a task is being made.
        self.home.failed = None;
        self.start_problem = None;
        let words = first_words(&self.home.words.text);
        self.home.words.replace_text("");
        self.home.held = Some(words.clone());
        self.home.request = Some(Start {
            folder: self.state.selected_folder,
            words,
        });
    }

    /// Enter in the box: a start, but only when there are words (Enter in a
    /// blank box asks for nothing; the button is how an empty task is opened).
    pub fn submit_home(&mut self) {
        if first_words(&self.home.words.text).is_some() {
            self.request_start();
        }
    }

    /// The owner's press of Start, once.
    pub fn take_start(&mut self) -> Option<Start> {
        self.home.request.take()
    }

    /// Whether a task is being made.
    pub fn starting(&self) -> bool {
        self.home.starting()
    }

    /// The host could not make the task: the words come back into the box (what
    /// was typed since follows them) and the page says why, in the model's
    /// words. Nothing happens when no start was waiting for an answer.
    pub fn start_failed(&mut self, problem: StartProblem) {
        let Some(held) = self.home.held.take() else {
            return;
        };
        if let Some(words) = held {
            let back = restore_words(&words, &self.home.words.text);
            self.home.words.replace_text(back);
        }
        self.home.failed = Some(problem);
        self.start_problem = Some(problem);
    }

    /// What the page says of the last try, from what the host saw: `seen` is
    /// the app's own problem (a refused open, the cap) and is the newest word,
    /// so it comes first. The problem a failed start ended in stays under it
    /// while `holds` says its cause does (until the next press, for a cause
    /// that is not a state): the app no longer reporting a problem does not
    /// take it away.
    pub fn settle_start_problem(
        &mut self,
        seen: Option<StartProblem>,
        holds: impl Fn(StartProblem) -> bool,
    ) {
        if self.home.failed.is_some_and(|p| !holds(p)) {
            self.home.failed = None;
        }
        self.start_problem = seen.or(self.home.failed);
    }

    /// The host made the task `id`: the words go to its own composer and are
    /// sent when it can take them. `false` when the page does not have the task
    /// yet; the words are still held, and the host asks again.
    pub fn start_succeeded(&mut self, id: &str) -> bool {
        let Some(held) = &self.home.held else {
            return true;
        };
        if let Some(words) = held.clone() {
            if !self.task.first_message(id, &words) {
                return false;
            }
        }
        self.home.held = None;
        true
    }

    /// A starter card was pressed: its words go in the box, unless the box
    /// holds the owner's own (the cards are then not drawn).
    pub fn pick_starter(&mut self, at: usize) {
        if let Some(words) = starter_words(at, &self.home.words.text) {
            self.home.words.replace_text(words);
        }
    }
}
