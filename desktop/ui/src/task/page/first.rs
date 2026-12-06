//! The first message of a task started from the home page: the words go into
//! the new task's own composer and are sent when the task can take a prompt
//! (the model's `FirstMessage` decides when, and when to leave them alone).

use tole_desktop_model::task::{Composer, FirstMessage, FirstStep, SendMode, Submission};

use super::TaskPage;

impl TaskPage {
    /// The words a start on the home page carried, for task `id`: they are put
    /// in its box, before anything already there (`Composer::restore` puts
    /// them first; nothing is lost) and the two go out as one message as soon
    /// as the task can take a prompt. Until then, and if the send
    /// is refused, they stay in the box. `false` when the page has no such
    /// task yet (the host asks again when it has).
    pub fn first_message(&mut self, id: &str, words: &str) -> bool {
        let Some(pane) = self.panes.get_mut(id) else {
            return false;
        };
        let mut box_ = Composer::with_text(pane.composer.text.clone());
        box_.restore(Submission {
            mode: SendMode::Send,
            text: words.to_owned(),
            attachments: Vec::new(),
        });
        pane.composer.replace_text(box_.text.clone());
        pane.first = Some(FirstMessage::new(box_.text));
        self.settle_first(id);
        true
    }

    /// Whether the first message of `id` has not been sent or given up yet.
    pub fn first_pending(&self, id: &str) -> bool {
        self.panes.get(id).is_some_and(|p| p.first.is_some())
    }

    /// Send the first message of `id` if the task can take it now, or let it
    /// go when the owner has changed the box. Called when the view changes.
    pub(super) fn settle_first(&mut self, id: &str) {
        let Some(pane) = self.panes.get_mut(id) else {
            return;
        };
        let Some(first) = &pane.first else {
            return;
        };
        match first.step_for(&pane.composer.text, &pane.view) {
            FirstStep::Wait => {}
            FirstStep::Drop => pane.first = None,
            FirstStep::Send => {
                pane.first = None;
                self.enter(id, false);
            }
        }
    }
}
