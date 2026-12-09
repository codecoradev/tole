//! "Open the folder" on the live host: the requests the model collected go to
//! the opener, and its answers go back to the pages of their tasks.

use tole_desktop_model::OpenOutcome;

use crate::host::{LiveHost, MAX_OPENING};

impl LiveHost {
    /// The folders the owner asked to open, each once, to the opener, and the
    /// answers it has for earlier ones, to the pages of their tasks. Needs no
    /// app (the serve is not asked) and never waits: the opener does its disk
    /// work elsewhere. A press for a task whose open has not been answered
    /// waits for that answer and is dropped, and so is one past
    /// [`MAX_OPENING`] (said as a failure). Whether the model changed.
    pub(super) fn open_folders(&mut self) -> bool {
        let mut any = false;
        for request in self.shell.take_folder_requests() {
            any = true;
            if self.opening.iter().any(|(_, task)| *task == request.task) {
                continue;
            }
            if self.opening.len() >= MAX_OPENING {
                self.shell.folder_opened(&request.task, OpenOutcome::Failed);
                continue;
            }
            let ticket = self.next_ticket;
            self.next_ticket += 1;
            self.opening.push((ticket, request.task));
            self.opener.start(ticket, &request.target);
        }
        for (ticket, outcome) in self.opener.finished() {
            if let Some(at) = self.opening.iter().position(|(t, _)| *t == ticket) {
                let (_, task) = self.opening.remove(at);
                self.shell.folder_opened(&task, outcome);
                any = true;
            }
        }
        any
    }
}
