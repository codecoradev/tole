//! The first message of a task started from the home page.
//!
//! The words the owner wrote on the home page go into the new task's own
//! composer, so a refusal gives them back there by the rules every send
//! follows (`Outbox`). They are sent by themselves as soon as the task can
//! take a prompt, and only while they are still exactly what the box holds:
//! once the owner has changed them, the box is theirs and nothing is sent for
//! them. Until then the words stay in the box, visible, never lost.

use super::status::SendMode;
use super::view::{LinkState, TaskView};

/// What to do with the first message now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstStep {
    /// The task cannot take a prompt yet: keep the words in the box.
    Wait,
    /// Send the box as a prompt now.
    Send,
    /// The owner changed the box: leave it to them, send nothing.
    Drop,
}

/// The words handed to a new task, until they are sent or the owner takes over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstMessage {
    words: String,
}

impl FirstMessage {
    pub fn new(words: impl Into<String>) -> Self {
        FirstMessage {
            words: words.into(),
        }
    }

    /// The words that were handed over (what the box holds first).
    pub fn words(&self) -> &str {
        &self.words
    }

    /// What to do given what the box holds (`typed`) and the task's view: the
    /// task takes a prompt when its driver is connected (a command to a task
    /// with no driver is refused, and the words would come back with a note
    /// for nothing) and its send mode is a prompt, not a note or nothing.
    pub fn step_for(&self, typed: &str, view: &TaskView) -> FirstStep {
        let ready = view.link == LinkState::Live
            && view.status.send == SendMode::Send
            && view.can_send(typed);
        self.step(typed, ready)
    }

    /// What to do given what the box holds (`typed`) and whether the task can
    /// take a prompt now (`ready`).
    pub fn step(&self, typed: &str, ready: bool) -> FirstStep {
        if typed != self.words {
            FirstStep::Drop
        } else if ready {
            FirstStep::Send
        } else {
            FirstStep::Wait
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{TaskState, Viewport};

    #[test]
    fn the_words_wait_until_the_task_can_take_a_prompt_then_go() {
        let first = FirstMessage::new("sort the invoices");
        assert_eq!(first.step("sort the invoices", false), FirstStep::Wait);
        assert_eq!(first.step("sort the invoices", true), FirstStep::Send);
        assert_eq!(first.words(), "sort the invoices");
    }

    #[test]
    fn a_box_the_owner_changed_is_theirs_and_nothing_is_sent_for_it() {
        let first = FirstMessage::new("sort the invoices");
        assert_eq!(
            first.step("sort the invoices by month", true),
            FirstStep::Drop
        );
        assert_eq!(first.step("", true), FirstStep::Drop);
        assert_eq!(first.step("", false), FirstStep::Drop);
    }

    #[test]
    fn only_a_connected_task_that_takes_prompts_is_ready() {
        let first = FirstMessage::new("go");
        let live = TaskView::of_state(&TaskState::new(false), Viewport::default(), 1);
        assert_eq!(live.link, LinkState::Live);
        assert_eq!(first.step_for("go", &live), FirstStep::Send);
        // No driver yet: the words wait, they are not sent into a refusal.
        assert_eq!(
            first.step_for("go", &TaskView::empty(false)),
            FirstStep::Wait
        );
        for link in [LinkState::Lost, LinkState::Stopped] {
            let view = TaskView {
                link,
                ..live.clone()
            };
            assert_eq!(first.step_for("go", &view), FirstStep::Wait, "{link:?}");
        }
        // A turn that is running takes a note, and the first message is a prompt.
        let mut running = live.clone();
        running.status.send = SendMode::Steer;
        assert_eq!(first.step_for("go", &running), FirstStep::Wait);
        // The owner's own edit wins over everything.
        assert_eq!(first.step_for("go on", &live), FirstStep::Drop);
    }
}
