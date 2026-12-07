//! The rail's usage gauge: the context fullness of the task in the main area.
//!
//! The app reads each open task's usage from the serve (`GET
//! /sessions/{id}/status`, once the history is in and after every turn) and
//! hands it to the task page in the view of the task (`TaskView::panel`). The
//! rail shows one gauge, so the rule is the simplest one that is not a guess:
//! the task the owner is looking at. No task shown (the home page, a section),
//! no view yet, or a usage the serve did not give is unknown, and unknown draws
//! no gauge: never a gauge at zero, and never another task's number.

use tole_desktop_model::task::{is_session_id, PanelUsage};

use crate::hooks::Frame;

/// The usage of the task shown, as the task page last took it. The hook runs on
/// every pump, so it reads the view the page already holds and never asks the
/// app for one: the driver builds a whole view (the transcript's window and the
/// panel's feed) on each such ask, and the tasks hook already asks when the app
/// said something changed.
pub fn of_shown_task(frame: &Frame<'_>) -> Option<PanelUsage> {
    let id = frame.shell.task.shown()?;
    if !is_session_id(id) {
        return None;
    }
    frame.shell.task.view(id)?.panel.usage
}
