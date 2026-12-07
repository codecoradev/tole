//! What the window shows besides the shell state, and what it asks of the app
//! behind it. No toolkit type: the rules are tested without a window.
//!
//! The shell state ([`ShellState`]) holds the connection dot and the sidebar
//! counts, and the app brings it up to date (`backend::shell::apply`). Two
//! things it cannot hold are here:
//!
//! - **The notice**: while the local serve is not ready (starting, restarting,
//!   stopped, failed) the window says so in words, with the button the failure
//!   calls for ([`ServeState::owner_action`]): "Try again" or "Restart Tole".
//!   A ready serve has no notice: the connection dot says it.
//! - **The skills count**: the shell's count of new skills and tools is a plain
//!   number and cannot say "not known", so while the app says it is not known
//!   the sidebar shows the unknown mark, as it does for approvals, never a zero.

use std::time::Duration;

#[cfg(unix)]
use super::approvals::{ApprovalsCall, ApprovalsRefused};
#[cfg(unix)]
use super::automations::{AutomationsCall, AutomationsRefused};
#[cfg(unix)]
use crate::driver::approvals::ApprovalsView;
#[cfg(unix)]
use crate::driver::automations::AutomationsView;
use tole_desktop_model::approvals::ApprovalsState;
use tole_desktop_model::discussions::{DiscussionsCall, DiscussionsRefused, DiscussionsView};
use tole_desktop_model::settings::SettingsFeed;
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::task::Resume;
use tole_desktop_model::tokens::Tone;
use tole_desktop_model::{
    strings, OwnerAction, Section, ServeState, SessionIndex, ShellState, SkillsPane,
};

#[cfg(unix)]
use super::task::TaskCall;
#[cfg(unix)]
use crate::backend::TaskRefused;
#[cfg(unix)]
use crate::driver::task::TaskView;

/// How often the window asks [`Source::changed`]. The backend tells at most
/// every 100 ms, so a change shows within about 150 ms.
pub const LOOK_EVERY: Duration = Duration::from_millis(50);

/// What the window reads from, and calls on, the app behind it. Everything is
/// called on the window's thread and must return at once.
pub trait Source {
    /// Something changed since the last look; clears the flag. Cheap.
    fn changed(&self) -> bool;

    /// Bring `shell` up to the app's state as of now and say what else the
    /// window shows.
    fn refresh(&self, shell: &mut ShellState) -> Status;

    /// The owner pressed the button of a failure. The work is the app's, off
    /// this thread; the result arrives as the next [`refresh`](Self::refresh).
    fn owner_action(&self, action: OwnerAction);

    /// An open task as of now (`None`: not open, or no driver for it yet).
    /// Cheap and never blocks. A source with no tasks has none.
    #[cfg(unix)]
    fn task_view(&self, session: &str) -> Option<TaskView> {
        let _ = session;
        None
    }

    /// The tasks the window has open, in the order they were opened.
    fn open_tasks(&self) -> Vec<String> {
        Vec::new()
    }

    /// Stop following `session`: its tab closes. The task itself goes on
    /// where it runs; only this window lets go of it.
    fn close_task(&self, session: &str) {
        let _ = session;
    }

    /// "New task": make a session in `folder` (the serve's workspace when
    /// `None`) and open it as a task. Returns at once: the task shows in
    /// [`open_tasks`](Self::open_tasks) when the serve made it.
    fn new_task(&self, folder: Option<&str>) {
        let _ = folder;
    }

    /// Open a task that already exists (a row of the task list the owner
    /// pressed): follow `session` from now on. Returns at once. `None` when it
    /// is open now (or was); otherwise why it is not. A source with no tasks
    /// opens none.
    fn open_task(&self, session: &str) -> Option<StartProblem> {
        let _ = session;
        Some(StartProblem::NotReady)
    }

    /// Where the making live of a past task stands: [`Resume::Resuming`] while
    /// the serve is asked (the task has no view yet), [`Resume::Failed`] when it
    /// could not (the view is the history only), [`Resume::None`] otherwise. A
    /// source that resumes nothing says none.
    fn task_resume(&self, session: &str) -> Resume {
        let _ = session;
        Resume::None
    }

    /// Why the last [`new_task`](Self::new_task) did not start a task
    /// (refused, or the serve could not make it); `None` when it did, or none
    /// was tried.
    fn new_task_problem(&self) -> Option<StartProblem> {
        None
    }

    /// The last [`new_task`](Self::new_task) did not start a task.
    fn new_task_failed(&self) -> bool {
        self.new_task_problem().is_some()
    }

    /// What the owner did in an open task. Returns at once; the reason it did
    /// nothing, if it did not, is the answer.
    #[cfg(unix)]
    fn task_call(&self, session: &str, call: TaskCall) -> Result<(), TaskRefused> {
        let _ = (session, call);
        Err(TaskRefused::NotOpen)
    }

    /// The sidebar's list of sessions, past and live, as the app knows it now:
    /// how sure the list is (unknown, ready, partial, unreachable) and the rows
    /// the model kept. Cheap and never blocks. A source with no index says what
    /// the driver says before it has read anything: unknown, never an empty
    /// list.
    fn session_index(&self) -> SessionIndex {
        SessionIndex::unknown()
    }

    /// The Skills and tools page as the app knows it now: the tabs, their
    /// loads and rows, and whether a call is out. `None` for a source with no
    /// such page (the window then shows it as not read yet).
    fn skills_page(&self) -> Option<SkillsPane> {
        None
    }

    /// The owner pressed Refresh on the Skills and tools page: read both lists
    /// again. The work is the app's, off this thread; the result arrives as the
    /// next [`skills_page`](Self::skills_page).
    fn refresh_skills(&self) {}

    /// What the Settings pages last read (`GET /info`, `/models`, `/profiles`).
    /// A source with no read, or no serve, reads as unread, never as empty.
    fn settings_read(&self) -> SettingsFeed {
        SettingsFeed::default()
    }

    /// The Settings pages opened or "Read again" was pressed: read the routes
    /// now, off this thread (the result is the next `settings_read`). Calls
    /// before the read starts are one read.
    fn refresh_settings(&self) {}

    /// The Approvals page as of now. Cheap and never blocks. A source with no
    /// approvals reads as the driver does when nothing is known: the list is
    /// not known, never empty.
    #[cfg(unix)]
    fn approvals(&self) -> ApprovalsView {
        ApprovalsView::unknown()
    }

    /// The Approvals queue itself as of now, for a host that draws from its own
    /// copy of the model (the Rune window): the same state
    /// [`approvals`](Self::approvals) is worked out from. A source with no
    /// approvals gives the fresh state, which is unknown, never empty.
    fn approvals_state(&self) -> ApprovalsState {
        ApprovalsState::new()
    }

    /// What the owner did on the Approvals page. Returns at once; the outcome
    /// is the next [`approvals`](Self::approvals). `Err` says nothing was sent.
    #[cfg(unix)]
    fn approvals_call(&self, call: ApprovalsCall) -> Result<(), ApprovalsRefused> {
        let _ = call;
        Err(ApprovalsRefused::NoServe)
    }

    /// The Automations page as of now. Cheap and never blocks. A source with no
    /// automations reads as the driver does before it has read anything: the
    /// list is not read, never empty.
    #[cfg(unix)]
    fn automations(&self) -> AutomationsView {
        AutomationsView::not_loaded()
    }

    /// What the owner did on the Automations page. Returns at once; the outcome
    /// is the next [`automations`](Self::automations). `Err` says nothing was sent.
    #[cfg(unix)]
    fn automations_call(&self, call: AutomationsCall) -> Result<(), AutomationsRefused> {
        let _ = call;
        Err(AutomationsRefused::NoServe)
    }

    /// The Discussions page's data as of now, for a host with its own copy of
    /// the model. Cheap, never blocks; a source with none reads as not loaded.
    fn discussions(&self) -> DiscussionsView {
        DiscussionsView::default()
    }

    /// What the owner did on the Discussions page; `Err` says nothing was sent.
    fn discussions_call(&self, call: DiscussionsCall) -> Result<(), DiscussionsRefused> {
        let _ = call;
        Err(DiscussionsRefused::NoServe)
    }
}

/// A source shared with its owner: the window holds one clone and the host
/// keeps another, to end the app after the window closed.
impl<T: Source + ?Sized> Source for std::rc::Rc<T> {
    fn changed(&self) -> bool {
        (**self).changed()
    }

    fn refresh(&self, shell: &mut ShellState) -> Status {
        (**self).refresh(shell)
    }

    fn owner_action(&self, action: OwnerAction) {
        (**self).owner_action(action);
    }

    fn open_tasks(&self) -> Vec<String> {
        (**self).open_tasks()
    }

    fn close_task(&self, session: &str) {
        (**self).close_task(session);
    }

    fn new_task(&self, folder: Option<&str>) {
        (**self).new_task(folder);
    }

    fn open_task(&self, session: &str) -> Option<StartProblem> {
        (**self).open_task(session)
    }

    fn new_task_problem(&self) -> Option<StartProblem> {
        (**self).new_task_problem()
    }

    fn task_resume(&self, session: &str) -> Resume {
        (**self).task_resume(session)
    }

    fn new_task_failed(&self) -> bool {
        (**self).new_task_failed()
    }

    #[cfg(unix)]
    fn task_view(&self, session: &str) -> Option<TaskView> {
        (**self).task_view(session)
    }

    #[cfg(unix)]
    fn task_call(&self, session: &str, call: TaskCall) -> Result<(), TaskRefused> {
        (**self).task_call(session, call)
    }

    fn session_index(&self) -> SessionIndex {
        (**self).session_index()
    }

    fn skills_page(&self) -> Option<SkillsPane> {
        (**self).skills_page()
    }

    fn refresh_skills(&self) {
        (**self).refresh_skills();
    }

    fn settings_read(&self) -> SettingsFeed {
        (**self).settings_read()
    }

    fn refresh_settings(&self) {
        (**self).refresh_settings();
    }

    #[cfg(unix)]
    fn approvals(&self) -> ApprovalsView {
        (**self).approvals()
    }

    fn approvals_state(&self) -> ApprovalsState {
        (**self).approvals_state()
    }

    #[cfg(unix)]
    fn approvals_call(&self, call: ApprovalsCall) -> Result<(), ApprovalsRefused> {
        (**self).approvals_call(call)
    }

    #[cfg(unix)]
    fn automations(&self) -> AutomationsView {
        (**self).automations()
    }

    #[cfg(unix)]
    fn automations_call(&self, call: AutomationsCall) -> Result<(), AutomationsRefused> {
        (**self).automations_call(call)
    }

    fn discussions(&self) -> DiscussionsView {
        (**self).discussions()
    }

    fn discussions_call(&self, call: DiscussionsCall) -> Result<(), DiscussionsRefused> {
        (**self).discussions_call(call)
    }
}

/// What the window shows besides the shell state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// What the local serve is doing.
    pub serve: ServeState,
    /// The count of new skills and tools is not known now: the shell's
    /// [`ShellState::skills_new`] says `Unknown` too, and the sidebar shows
    /// the mark.
    pub skills_unknown: bool,
    /// There is an app behind the window to press a button on. False for a
    /// window whose app could not start: its notice then has no button, which
    /// would do nothing.
    pub actionable: bool,
}

/// The button of a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    pub action: OwnerAction,
    pub label: &'static str,
}

/// The line the window shows while the serve is not ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    /// Colour meaning of the line's dot.
    pub tone: Tone,
    /// The button, when the owner can do something about it.
    pub offer: Option<Offer>,
}

impl Status {
    /// The status of a window whose app could not start at all: a failed
    /// serve with no button (there is nothing to press it on).
    pub fn failed_to_start(detail: String) -> Self {
        Status {
            serve: ServeState::Failed(tole_desktop_model::ServeFailure::StartFailed { detail }),
            skills_unknown: true,
            actionable: false,
        }
    }

    /// The status of a window whose app's background link ended by itself.
    pub fn backend_ended() -> Self {
        Status::failed_to_start(strings::BACKEND_ENDED.to_owned())
    }

    /// The notice for the serve as it is now; none when it is ready.
    pub fn notice(&self) -> Option<Notice> {
        if self.serve.is_ready() {
            return None;
        }
        Some(Notice {
            text: strings::serve_state_label(&self.serve),
            tone: self.serve.connection_status().tone(),
            offer: self
                .serve
                .owner_action()
                .filter(|_| self.actionable)
                .map(|action| Offer {
                    action,
                    label: strings::owner_action_label(action),
                }),
        })
    }
}

/// What the sidebar draws beside `section`: the shell's own text, except the
/// skills row while its count is not known, which shows the unknown mark.
/// `status` is `None` for a window with no app behind it (a preview).
pub fn badge_text(status: Option<&Status>, shell: &ShellState, section: Section) -> Option<String> {
    let unknown = section == Section::SkillsAndTools && status.is_some_and(|s| s.skills_unknown);
    if unknown {
        return Some(strings::BADGE_UNKNOWN.to_owned());
    }
    shell.badge_text(section)
}

#[cfg(test)]
mod tests;
