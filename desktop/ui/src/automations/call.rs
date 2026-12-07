//! What the Automations page asks of the app behind the window, as plain data.

use tole_desktop_model::AutomationId;

/// What the owner did on the page. A press carries the id of the row that was
/// pressed, exactly as the serve gave it, never "whatever is selected": the
/// host takes the calls, one per press and oldest first, with
/// `ShellModel::take_automations_call` and does the work off the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutomationsCall {
    /// The switch of the row with this id: turn it on (`true`) or off. This
    /// is the other state than the one the serve last reported; the switch
    /// itself changes only when the serve answers.
    SetEnabled { id: AutomationId, enabled: bool },
    /// A row was picked: read what happened on its runs.
    Select(AutomationId),
    /// The notice under the table was dismissed.
    DismissNotice,
    /// "Open in Approvals" on a run that stopped to ask, by the id of its
    /// request. The shell is already on the Approvals page; the host picks
    /// the request in its list.
    OpenInApprovals(String),
}
