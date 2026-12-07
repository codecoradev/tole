//! The driver's view of a task as the model's.
//!
//! The task page reads `tole_desktop_model::task::TaskView`, the model's mirror
//! of the driver's own view (which the Rune crates cannot name). The two have
//! the same fields (the side panel's feed included: its text is cleaned again
//! by the model when the page takes it) except three that only the driver's approval answers use:
//! `deciding`, `undecidable` and `approvals_stale` are left out. The card a task
//! shows is drawn from the Approvals queue the page uses (see
//! `pages::approvals`), not from this view's `approvals` (which only say that
//! the task waits), and `undecidable` has already made Stop available in the
//! status row, so nothing the page draws depends on them.
//!
//! The name of the tab is the one thing cleaned again on the way: the driver's
//! model made it printable already, and the page puts it in the label of a
//! button, so the host does not rely on that (`printable` of a clean text is
//! the same text).

use tole_desktop::driver::task::{LinkState as DriverLink, TaskView as DriverView};
use tole_desktop_model::printable;
use tole_desktop_model::task::{LinkState, Resume, TaskView, MAX_TITLE_CHARS};

/// `view` as the model's view of the same task, field for field.
pub fn model_view(view: &DriverView) -> TaskView {
    TaskView {
        status: view.status,
        link: match view.link {
            DriverLink::Connecting => LinkState::Connecting,
            DriverLink::Live => LinkState::Live,
            DriverLink::Lost => LinkState::Lost,
            DriverLink::Stopped => LinkState::Stopped,
        },
        parked: view.parked,
        loading: view.loading,
        history_complete: view.history_complete,
        rows: view.rows.clone(),
        active: view.active.clone(),
        title: (view.title.as_deref())
            .map(|title| printable(title, MAX_TITLE_CHARS))
            .filter(|title| !title.is_empty()),
        window: view.window,
        total_rows: view.total_rows,
        approvals: view.approvals.clone(),
        last_send_uncertain: view.last_send_uncertain,
        ignored: view.ignored,
        draft: view.draft.clone(),
        owner_rows: view.owner_rows,
        driver: view.driver,
        panel: view.panel.clone(),
        // The driver knows nothing of a resume: the host says it (`Tasks::read`).
        resume: Resume::None,
    }
}
