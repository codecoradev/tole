//! The sidebar's list of tasks: the session index, with the window's own tasks
//! laid over it.
//!
//! **In**, on every change of the app (the hook runs when the app said
//! something changed): the index driver's list (`Source::session_index`) and the
//! rows of the tasks open here ([`rows::open_task_rows`]) go to the model's
//! [`SessionIndex::groups`](tole_desktop_model::SessionIndex::groups), which
//! decides everything: what the list is worth (unknown, ready, partial,
//! unreachable; it comes back with the groups as a note, which the shell draws
//! under the list: "Only the tasks open here are shown", "Some sessions are not
//! listed"), which rows are kept (ids the serve can have given, once each,
//! names cleaned), the overlay of a task that is open and listed, the grouping
//! by folder, the order and the counts. Nothing here words, orders or filters.
//!
//! What the host adds is only where the answer is not a list:
//!
//! - the serve is not ready: `None`, the list is not known;
//! - no row from the index (unknown, unreachable) and no task open: `None`, the
//!   model's answer. An unread list is never drawn as "no tasks".
//!
//! **Out**: a press on a row is the host's (`LiveHost::pump` forwards
//! `ShellModel::take_open` to `Source::open_task`), for an open task as for a
//! past one: the app refuses the fourth with the existing "too many open"
//! problem, and the task shows in the page once the app lists it.

use tole_desktop_model::IndexGroups;

use crate::hooks::Frame;
use crate::rows;

/// What the page keeps between two pumps: nothing, the app is the authority.
#[derive(Debug, Default)]
pub struct Groups;

impl Groups {
    /// The sidebar's groups for this pump; `None` is "not known".
    pub fn run(&mut self, f: &mut Frame<'_>) -> Option<IndexGroups> {
        if !f.shell.serve.as_ref().is_some_and(|s| s.is_ready()) {
            return None;
        }
        let (open, waiting) = rows::open_task_rows(f.source, &f.shell.state);
        f.source
            .session_index()
            .groups(&f.shell.state, &open, &waiting)
    }
}
