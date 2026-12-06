//! The sidebar's task list from what the app knows today: the open tasks.
//!
//! The app follows at most [`tole_desktop::driver::task::MAX_OPEN_TASKS`] tasks
//! at once (each holds one of the serve's event streams) and has no session
//! index driver yet, so the only tasks it can name are the ones open in this
//! window. They are the rows below, grouped by the model's own rule
//! ([`ShellState::task_groups`]): a row says what its task view says (its
//! title, whether the stream is up, whether a turn runs, whether it waits for an
//! OK) and nothing else. Nothing is made up for what the app does not know: a
//! row has no time and no preview. This is a placeholder for the index (see
//! [`PageHooks::groups`](crate::hooks::PageHooks::groups)); until then the list
//! is not the owner's whole history.
//!
//! An id that is not a session id ([`is_session_id`]) is no row: it would go
//! into an element key and into the press that opens the task, so a host that
//! was handed one (the backend refuses them, this is the second check) draws
//! nothing for it.
//!
//! Every task is placed in the first folder of the shell: the serve's workspace,
//! which is where "New task" starts a session when no folder is named.

use tole_desktop::ui::Source;
use tole_desktop_model::task::{is_session_id, Phase};
use tole_desktop_model::{RawTaskRow, ShellState, TaskGroup};

/// The groups of the tasks open now. A task whose driver is not up (the serve
/// is starting again) is a row that is not live and not started yet.
pub fn open_task_groups(source: &dyn Source, state: &ShellState) -> Vec<TaskGroup> {
    let folder = state.folders.first().map(|f| f.path.clone());
    let mut raws = Vec::new();
    let mut waiting = Vec::new();
    for id in source.open_tasks() {
        if !is_session_id(&id) {
            continue;
        }
        let view = source.task_view(&id);
        let phase = view.as_ref().map(|v| v.status.phase);
        if phase == Some(Phase::WaitingApproval) {
            waiting.push(id.clone());
        }
        raws.push(RawTaskRow {
            name: view.as_ref().and_then(|v| v.title.clone()),
            folder: folder.clone().unwrap_or_default(),
            last_activity_ms: None,
            live: view
                .as_ref()
                .is_some_and(|v| v.link == tole_desktop::driver::task::LinkState::Live),
            busy: phase == Some(Phase::Working),
            started: view.as_ref().is_some_and(|v| v.status.started),
            preview: None,
            new_replies: None,
            id,
        });
    }
    state.task_groups(&raws, &waiting)
}
