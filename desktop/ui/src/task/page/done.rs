//! What the page keeps of a task's Done card and of "Open the folder": whether
//! the technical details are open, and what the host last said of opening the
//! folder. The card and the Files tab read the same answer. The rules are the
//! model's (`TaskDone`, `open_outcome`); this holds the window's own switches.

use tole_desktop_model::OpenOutcome;

use super::TaskPage;

/// The window's own state of the Done card of one task.
#[derive(Debug, Clone, Default)]
pub struct DoneUi {
    /// "Show technical details" is open.
    pub details_open: bool,
    /// What the host said of the last press of "Open the folder"; `None`
    /// before a press and after one that is being answered.
    pub folder: Option<OpenOutcome>,
}

impl DoneUi {
    /// The note under the button after an open that did not work.
    pub fn folder_note(&self) -> Option<&'static str> {
        tole_desktop_model::strings::done::open_outcome(self.folder?)
    }
}

impl TaskPage {
    /// "Show technical details" or "Hide technical details" of the Done card
    /// of `id`: the window's own switch.
    pub fn toggle_done_details(&mut self, id: &str) {
        if let Some(pane) = self.panes.get_mut(id) {
            pane.done.details_open = !pane.done.details_open;
        }
    }

    /// The host's answer to "Open the folder" of `id` (`None`: a new press
    /// forgets the last answer).
    pub fn set_folder_outcome(&mut self, id: &str, outcome: Option<OpenOutcome>) {
        if let Some(pane) = self.panes.get_mut(id) {
            pane.done.folder = outcome;
        }
    }
}
