//! The string table: every word the window shows.
//!
//! One module so wording is reviewed in one place and a later translation has
//! one file to start from. The UI layer reads these; it holds no copy of its
//! own. Wording follows the design draft (plain words for people who are not
//! technical) and is still a draft.

use crate::{
    ConnectionStatus, ConnectionsError, EndpointError, OwnerAction, PlainHttp, Section,
    ServeFailure, ServeState, Target,
};

use crate::plain::outside;

pub use crate::approvals::strings as approvals;

pub const APP_NAME: &str = "Tole";
pub const WINDOW_TITLE: &str = "Tole";

/// The sidebar label of a section.
pub fn section_label(section: Section) -> &'static str {
    match section {
        Section::NewTask => "New task",
        Section::Search => "Search",
        Section::Approvals => "Approvals",
        Section::Automations => "Automations",
        Section::Discussions => "Discussions",
        Section::SkillsAndTools => "Skills and tools",
        Section::Settings => "Settings",
    }
}

/// Shown by a build without the `gpui` feature (a developer message, not UI).
pub const NO_WINDOW_TOOLKIT: &str = "this build has no window toolkit; rebuild with `--features gpui` (see docs/design/desktop/README.md)";

/// The reason the window cannot open when there is no display to open it on
/// (a developer message).
pub const NO_DISPLAY: &str =
    "no display is available (on Linux, DISPLAY or WAYLAND_DISPLAY must name one)";

/// Why the app does not start the serve when it was started in `/` (a file
/// manager or launcher does that): a serve rooted there could read the whole
/// disk. Shown after "Tole did not start: ".
pub const WORKSPACE_IS_ROOT: &str = "the folder the app was started in is the top of the disk, so Tole will not work in it. Start the app from the project folder instead.";

/// The same for the home folder, which is too broad to be a workspace.
pub const WORKSPACE_IS_HOME: &str = "the folder the app was started in is your home folder, which is too broad for Tole to work in. Start the app from the project folder instead.";

/// The app could not start the threads it needs.
pub fn start_threads_failed(detail: &str) -> String {
    format!("the app could not start its background services: {detail}")
}

/// The thread that starts Tole could not be started.
pub fn launch_thread_failed(detail: &str) -> String {
    format!("could not start a thread: {detail}")
}

/// Starting Tole panicked.
pub fn launch_panicked(detail: &str) -> String {
    format!("starting Tole panicked: {detail}")
}

/// The app's background link ended by itself (a worker panicked): what the
/// window shows from then on. Shown after "Tole did not start: ".
pub const BACKEND_ENDED: &str = "the app's link to Tole in the background ended unexpectedly (an internal error). Close the window and open it again.";

/// Prefix of the error when the window cannot open (a developer message).
pub const WINDOW_FAILED: &str = "cannot open the window";

pub const BREADCRUMB_SEPARATOR: &str = "/";
/// Shown on a page that is not built yet.
pub const SECTION_PLACEHOLDER: &str = "This page is not built yet.";

pub const FOLDERS_CAPTION: &str = "FOLDERS";
/// Shown under the folders caption while they are sample data.
pub const FOLDERS_SAMPLE_NOTE: &str = "Sample folders (preview)";
pub const FOLDERS_EMPTY: &str = "No folders yet";

/// The name of the header button while the sidebar is shown (what a press does).
pub const SIDEBAR_HIDE: &str = "Hide the sidebar";
/// The name of the header button while the sidebar is hidden.
pub const SIDEBAR_SHOW: &str = "Show the sidebar";

/// The relative time of a row less than a minute old ("2m", "1d" follow).
pub const RELATIVE_NOW: &str = "now";

/// The label of a sidebar tab.
pub fn sidebar_tab_label(tab: crate::SidebarTab) -> &'static str {
    match tab {
        crate::SidebarTab::All => "All",
        crate::SidebarTab::NeedsYou => "Needs you",
    }
}

/// The label of a status filter.
pub fn status_filter_label(status: crate::StatusFilter) -> &'static str {
    match status {
        crate::StatusFilter::Working => "Working",
        crate::StatusFilter::NeedsYou => "Needs you",
        crate::StatusFilter::Done => "Done",
    }
}

/// The list when a search or filter leaves nothing, and when there is no task.
pub const SIDEBAR_NO_MATCH: &str = "No task matches";
pub const SIDEBAR_NO_TASKS: &str = "No tasks yet";

/// Under the list when the index was not read: what the list is.
pub const SIDEBAR_NOTE_ONLY_OPEN: &str = "Only the tasks open here are shown";
/// Under the list when the index was read in part.
pub const SIDEBAR_NOTE_PARTIAL: &str = "Some sessions are not listed";

/// The chip of a row that belongs to a folder (next to the quick-chat chip).
pub const SIDEBAR_CHIP_TASK: &str = "Task";
/// The chip of a row that belongs to no folder the owner added.
pub const SIDEBAR_CHIP_QUICK_CHAT: &str = "Quick chat";

/// The sentence under the list for a note of the model's.
pub fn list_note(note: crate::ListNote) -> &'static str {
    match note {
        crate::ListNote::OnlyOpen => SIDEBAR_NOTE_ONLY_OPEN,
        crate::ListNote::Partial => SIDEBAR_NOTE_PARTIAL,
    }
}

/// The group-header action: fold and unfold the group.
pub const SIDEBAR_GROUP_COLLAPSE: &str = "Collapse";
/// The group-header action: start a new task in this folder.
pub const SIDEBAR_GROUP_NEW_TASK: &str = "New task";

/// A row whose replies counter is known reads this; the number is appended
/// ("3 new replies"). One reply reads the singular form.
pub const SIDEBAR_NEW_REPLIES: &str = "new replies";
/// The singular of [`SIDEBAR_NEW_REPLIES`] ("1 new reply").
pub const SIDEBAR_NEW_REPLY: &str = "new reply";

/// Beside the approvals row while the list is not known (never a zero).
pub const BADGE_UNKNOWN: &str = "?";

/// The panel tabs of the task view (#1031).
pub const PANEL_TAB_FILES: &str = "Files";
pub const PANEL_TAB_CHANGES: &str = "Changes";
pub const PANEL_TAB_HISTORY: &str = "History";
pub const PANEL_TAB_USAGE: &str = "Usage";

/// The Files summary line: the count is prepended ("3 files").
pub const PANEL_FILES_SUMMARY: &str = "files";
/// The Changes summary line: the count is prepended ("2 changed files").
pub const PANEL_CHANGES_SUMMARY: &str = "changed files";
/// The Files sort labels and the composer's context prefix.
pub const PANEL_SORT_NEWEST: &str = "Newest";
pub const PANEL_SORT_PATH: &str = "Path";
pub const PANEL_CONTEXT_PREFIX: &str = "Context ";
/// A loaded tab that genuinely holds nothing.
pub const PANEL_EMPTY: &str = "Nothing here yet";

/// The chip text of a row: which of the two kinds it is.
pub fn sidebar_row_chip(kind: crate::RowKind) -> &'static str {
    match kind {
        crate::RowKind::Task => SIDEBAR_CHIP_TASK,
        crate::RowKind::QuickChat => SIDEBAR_CHIP_QUICK_CHAT,
    }
}

/// The group-header action label.
pub fn sidebar_group_action_label(action: crate::TaskGroupAction) -> &'static str {
    match action {
        crate::TaskGroupAction::Collapse => SIDEBAR_GROUP_COLLAPSE,
        crate::TaskGroupAction::NewTask => SIDEBAR_GROUP_NEW_TASK,
    }
}

/// The replies counter of a row: `None` shows nothing (unknown, never zero),
/// one reply reads the singular form, more read the plural form.
pub fn sidebar_replies_text(replies: Option<u32>) -> Option<String> {
    match replies? {
        0 => None,
        1 => Some(format!("1 {SIDEBAR_NEW_REPLY}")),
        n => Some(format!("{n} {SIDEBAR_NEW_REPLIES}")),
    }
}

/// The count beside a sidebar row, in words: "3" for approvals, then "2 on",
/// "1 needs you" and "2 new" as in board S2. Sections without a count get the
/// bare number.
pub fn badge_label(section: Section, count: usize) -> String {
    match section {
        Section::Automations => format!("{count} on"),
        Section::Discussions => format!("{count} needs you"),
        Section::SkillsAndTools => format!("{count} new"),
        _ => count.to_string(),
    }
}

/// Caption above the folder chips of the home page.
pub const HOME_FOLDERS_CAPTION: &str = "Working folder";
/// Home page, no folders yet.
pub const HOME_FOLDERS_EMPTY: &str =
    "You have no working folders yet. Add one to give Tole a place to work.";
/// The primary button of the home page.
pub const HOME_START: &str = "New task";
/// Under the button while it cannot be pressed.
pub const HOME_START_BLOCKED: &str = "Tole is not connected yet, so a task cannot start.";

/// Why the last try did not start a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartProblem {
    /// This many tasks are open already.
    TooMany { max: usize },
    /// Tole is not connected (starting, restarting, failed, stopped).
    NotReady,
    /// The last one is still being started.
    Busy,
    /// Tole answered that it could not (the folder, or an error of its own).
    ServeFailed,
    /// Anything else (the system could not start the work).
    Other,
}

/// Under the button when the last try did not start a task: what happened and
/// what to do about it, in that case's own words.
pub fn start_problem_text(problem: StartProblem) -> String {
    match problem {
        StartProblem::TooMany { max } => {
            format!("At most {max} tasks can be open at once. Close one and try again.")
        }
        StartProblem::NotReady => {
            "Tole is not connected yet. Wait until it says connected and try again.".to_owned()
        }
        StartProblem::Busy => "Tole is still starting the last task.".to_owned(),
        StartProblem::ServeFailed => {
            "Tole could not start the task in this folder. Try again, or choose another folder."
                .to_owned()
        }
        StartProblem::Other => "Tole could not start the task. Try again.".to_owned(),
    }
}

pub const HOME_TITLE: &str = "What would you like Tole to do?";
pub const HOME_SUBTITLE: &str =
    "Describe it in your own words. Tole shows its plan and asks before it changes anything.";

/// Where the desktop is connected: this computer, or the remote server by the
/// name the owner gave it.
pub fn target_label(target: &Target) -> String {
    match target {
        Target::ThisComputer => "This computer".to_owned(),
        Target::Remote { name } => format!("{name} (remote server)"),
    }
}

/// How the connection is going, shown next to [`target_label`].
pub fn status_label(status: ConnectionStatus) -> &'static str {
    match status {
        ConnectionStatus::Preview => "Not connected (preview)",
        ConnectionStatus::Connecting => "connecting",
        ConnectionStatus::Connected => "connected",
        ConnectionStatus::Unreachable => "not reachable",
    }
}

/// What the local serve is doing, for the connection line and the state page.
pub fn serve_state_label(state: &ServeState) -> String {
    match state {
        ServeState::Starting => "Starting Tole in the background".to_owned(),
        ServeState::Attached { version } => {
            format!("Connected to Tole {} on this computer", outside(version))
        }
        ServeState::Running { version } => {
            format!("Tole {} is running on this computer", outside(version))
        }
        ServeState::Restarting { attempt, retry_in } => format!(
            "Tole stopped. Starting it again in {} s (try {attempt})",
            retry_in.as_secs().max(1)
        ),
        ServeState::Stopping => "Stopping Tole".to_owned(),
        ServeState::Stopped => "Tole is stopped".to_owned(),
        ServeState::Failed(failure) => serve_failure_text(failure),
    }
}

/// Why the local serve cannot be used, in words for the owner.
pub fn serve_failure_text(failure: &ServeFailure) -> String {
    match failure {
        ServeFailure::Unsupported => {
            "This computer cannot run Tole in the background from the desktop yet.".to_owned()
        }
        ServeFailure::BinaryNotFound => {
            "The desktop cannot find the tole program. Install it, or set its location in Settings."
                .to_owned()
        }
        ServeFailure::DirectoryNotPrivate { path, reason } => format!(
            "The folder {} is not private to you ({}), so the desktop will not use it. \
             Make it yours alone and try again.",
            outside(path),
            outside(reason)
        ),
        ServeFailure::VersionMismatch { found, expected } => {
            let seen = match found {
                Some(found) => format!("speaks version {found}"),
                None => "is too old to say which version it speaks".to_owned(),
            };
            format!(
                "The Tole running here {seen}; this desktop needs version {expected}. \
                 Restart it with the one that came with the desktop."
            )
        }
        ServeFailure::CredentialUnavailable => {
            "Tole is running here, but it was started by something else and the desktop cannot \
             sign in to it. Restart it from the desktop."
                .to_owned()
        }
        ServeFailure::NotTole => {
            "Something that is not Tole answers where the desktop expects it. Restart it from \
             the desktop."
                .to_owned()
        }
        ServeFailure::StartFailed { detail } => {
            format!("Tole did not start: {}", outside(detail))
        }
        ServeFailure::GaveUp { attempts, detail } => format!(
            "Tole stopped {attempts} times in a row and the desktop gave up: {}",
            outside(detail)
        ),
        ServeFailure::CouldNotStop => {
            "Tole did not stop when asked. It may still be running.".to_owned()
        }
    }
}

/// The button label a failure calls for.
pub fn owner_action_label(action: OwnerAction) -> &'static str {
    match action {
        OwnerAction::RestartServe => "Restart Tole",
        OwnerAction::Retry => "Try again",
    }
}

/// Why a server address was refused, in words for the owner.
pub fn endpoint_error_text(error: &EndpointError) -> String {
    match error {
        EndpointError::Empty => "Enter the address of the server.".to_owned(),
        EndpointError::Scheme => {
            "The address must start with https:// (or http:// for a trusted private network)."
                .to_owned()
        }
        EndpointError::CredentialInUrl => {
            "Leave the password or token out of the address. Enter it in the credential field."
                .to_owned()
        }
        EndpointError::QueryOrFragment => "The address of a server has no ? or # part.".to_owned(),
        EndpointError::Host => {
            "The address needs a server name or an IP address, for example https://tole.example.com."
                .to_owned()
        }
        EndpointError::Port => "The port must be a number from 1 to 65535.".to_owned(),
        EndpointError::Path => {
            "The address has a space or a control character in its path.".to_owned()
        }
        EndpointError::PlainHttp {
            host,
            why: PlainHttp::NotTrusted,
        } => format!(
            "http:// sends your credential in the clear, so it is only for this computer. For \
             {host}, use https://, or mark it as a trusted private network (a VPN or a network \
             you control)."
        ),
        EndpointError::PlainHttp {
            host,
            why: PlainHttp::PublicAddress,
        } => format!(
            "{host} is a public address. http:// is never used with one, even when marked \
             trusted. Use https://."
        ),
    }
}

/// Why a server entry was refused.
pub fn connections_error_text(error: &ConnectionsError) -> String {
    match error {
        ConnectionsError::RemoteDisabled => "Remote servers are turned off in Settings.".to_owned(),
        ConnectionsError::NameEmpty => "Give the server a name.".to_owned(),
        ConnectionsError::NameTooLong => {
            "The name is too long or has a control character.".to_owned()
        }
        ConnectionsError::NameTaken => "Another server has this name.".to_owned(),
        ConnectionsError::TooMany => "There are too many servers. Remove one first.".to_owned(),
        ConnectionsError::UnknownRemote => "That server is no longer in the list.".to_owned(),
        ConnectionsError::Endpoint(e) => endpoint_error_text(e),
    }
}

pub use crate::task_strings as task;

#[cfg(test)]
mod tests {
    use super::{start_problem_text, StartProblem};

    #[test]
    fn each_way_a_task_fails_to_start_says_its_own_thing() {
        let all = [
            StartProblem::TooMany { max: 3 },
            StartProblem::NotReady,
            StartProblem::Busy,
            StartProblem::ServeFailed,
            StartProblem::Other,
        ];
        let texts: Vec<_> = all.iter().map(|p| start_problem_text(*p)).collect();
        for (i, a) in texts.iter().enumerate() {
            assert!(!a.is_empty());
            assert!(
                texts[i + 1..].iter().all(|b| a != b),
                "two share a text: {a}"
            );
        }
        // The cap is said only when it is the reason, and with the number.
        assert!(texts[0].contains('3'));
        assert!(texts[1..].iter().all(|t| !t.contains("At most")));
    }

    use super::*;

    #[test]
    fn the_http_refusal_says_why_and_what_to_do() {
        let untrusted = endpoint_error_text(&EndpointError::PlainHttp {
            host: "10.0.0.5".into(),
            why: PlainHttp::NotTrusted,
        });
        assert!(untrusted.contains("10.0.0.5") && untrusted.contains("https://"));
        assert!(untrusted.contains("trusted private network"));
        let public = endpoint_error_text(&EndpointError::PlainHttp {
            host: "203.0.113.9".into(),
            why: PlainHttp::PublicAddress,
        });
        assert!(public.contains("public") && !public.contains("mark it"));
    }

    #[test]
    fn every_serve_state_has_a_label_and_a_failure_names_its_cause() {
        let attached = serve_state_label(&ServeState::Attached {
            version: "0.12.0".into(),
        });
        assert!(attached.contains("0.12.0"));
        let mismatch = serve_failure_text(&ServeFailure::VersionMismatch {
            found: Some(2),
            expected: 1,
        });
        assert!(mismatch.contains('2') && mismatch.contains('1') && mismatch.contains("Restart"));
        assert!(!serve_state_label(&ServeState::Stopped).is_empty());
        assert_ne!(
            owner_action_label(OwnerAction::Retry),
            owner_action_label(OwnerAction::RestartServe)
        );
    }

    #[test]
    fn every_section_has_a_distinct_nonempty_label() {
        let labels: Vec<_> = Section::ALL.iter().map(|s| section_label(*s)).collect();
        for (i, a) in labels.iter().enumerate() {
            assert!(!a.is_empty());
            assert!(labels[i + 1..].iter().all(|b| a != b));
        }
    }

    #[test]
    fn the_preview_status_says_it_is_not_connected() {
        let label = status_label(ConnectionStatus::Preview);
        assert!(label.contains("Not connected") && label.contains("preview"));
        assert_ne!(label, status_label(ConnectionStatus::Connected));
    }

    #[test]
    fn this_computer_wording_is_the_design_wording() {
        assert_eq!(target_label(&Target::ThisComputer), "This computer");
    }

    #[test]
    fn a_remote_server_is_labelled_by_its_name() {
        let label = target_label(&Target::Remote {
            name: "Office".to_owned(),
        });
        assert!(label.contains("Office") && label.contains("remote"));
    }

    #[test]
    fn counts_read_as_on_the_board() {
        assert_eq!(badge_label(Section::Approvals, 1), "1");
        assert_eq!(badge_label(Section::Automations, 2), "2 on");
        assert_eq!(badge_label(Section::Discussions, 1), "1 needs you");
        assert_eq!(badge_label(Section::SkillsAndTools, 2), "2 new");
    }
}

pub mod automations;
pub mod discussions;
pub mod home;
pub mod moments;
pub mod panel;
pub mod settings;
pub mod skills;
