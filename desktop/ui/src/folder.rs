//! "Open the folder" in the window: the press, the request the host takes and
//! what the host answers.
//!
//! The only thing here that reaches outside the window. The window does not
//! open anything: a press records a [`FolderRequest`] for the host (the
//! desktop process, which shows the folder in the computer's file manager
//! behind a small trait of its own), and the host says what happened
//! ([`ShellModel::folder_opened`]), which the page then words in the model's
//! words. No serve is asked: the serve has no file route, on purpose.
//!
//! Which folder is the model's rule ([`tole_desktop_model::task_folder`]): the
//! folder the owner added that the task's row belongs to, never a path from
//! the task's own text. A task with no such folder has no button, so a press
//! for one is never made, and one that arrives anyway (a stale press) is
//! dropped.

use tole_desktop_model::{task_folder, FolderTarget, OpenOutcome};

use crate::model::ShellModel;

/// The most requests held for the host at once; a press while the host has not
/// taken the earlier ones is dropped (the same press made twice opens once).
pub const MAX_FOLDER_REQUESTS: usize = 4;

/// One folder the host is asked to show, for the task whose button was pressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRequest {
    /// The task whose button it was: the host answers to it.
    pub task: String,
    pub target: FolderTarget,
}

impl ShellModel {
    /// The folder of task `id`, when it has one the host may open. The page
    /// draws "Open the folder" only for a task that has one.
    pub fn task_folder(&self, id: &str) -> Option<FolderTarget> {
        task_folder(&self.state, self.groups.as_deref(), id)
    }

    /// "Open the folder" of task `id` was pressed: ask the host once. What the
    /// last press said is forgotten.
    pub fn open_task_folder(&mut self, id: &str) {
        self.task.set_folder_outcome(id, None);
        let Some(target) = self.task_folder(id) else {
            return;
        };
        let pending = self.folder_requests.iter().any(|r| r.task == id);
        if pending || self.folder_requests.len() >= MAX_FOLDER_REQUESTS {
            return;
        }
        self.folder_requests.push_back(FolderRequest {
            task: id.to_owned(),
            target,
        });
    }

    /// The requests the host has not taken, oldest first, once.
    pub fn take_folder_requests(&mut self) -> Vec<FolderRequest> {
        self.folder_requests.drain(..).collect()
    }

    /// What the host did with the request of task `id`. Only a failure has
    /// words; an open that worked leaves the page as it was.
    pub fn folder_opened(&mut self, id: &str, outcome: OpenOutcome) {
        self.task.set_folder_outcome(id, Some(outcome));
    }
}
