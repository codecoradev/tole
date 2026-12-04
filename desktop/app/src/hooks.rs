//! The seam each page plugs into, so the host never changes when a page lands.
//!
//! A page of the shell (approvals, automations, skills and tools, a task) is
//! drawn by `tole-rune-ui` from model values it keeps in the [`ShellModel`], and
//! it records what the owner pressed as one-shot values the host takes. What it
//! cannot do is reach the app: the UI crate may not depend on the session
//! host's types. That connection is one method per page here. The host calls
//! each one once per pump (see [`LiveHost::pump`](crate::host::LiveHost::pump)),
//! after the shell was brought up to date, with a [`Frame`]: the app as a
//! `tole_desktop::ui::Source`, the shell model, and whether the app said
//! something changed since the last pump.
//!
//! A hook does the two directions of its page:
//!
//! - **in**: read the app's view when `frame.changed` (or whenever the page needs
//!   a read that the app does not signal) and write it into the page's model
//!   values on `frame.shell`;
//! - **out**: take the page's pending presses from `frame.shell` and call the
//!   app with them (`frame.source.approvals_call(..)`, `automations_call(..)`,
//!   `task_call(..)`, `refresh_skills()`).
//!
//! Every method has an empty default, so a page with no connection yet changes
//! nothing and costs nothing; the lead overrides the method of each page in its
//! own file when that page's branch lands. A hook runs on the window's thread
//! and must return at once (the `Source` calls are made to), and it should read
//! `frame.shell.state.section` to read only the page that is shown.
//!
//! Two hooks have a default that is not empty, because the shell needs their
//! value before any page exists: [`PageHooks::groups`] (the sidebar's task
//! list) and [`PageHooks::usage`] (the rail's gauge). The four page hooks run on
//! every pump (a page drains its presses on the frame they were made in); these
//! two run only when the app said something changed, and their answer replaces
//! the shell's value.

use std::fmt;

use tole_desktop::ui::Source;
use tole_desktop_model::task::PanelUsage;
use tole_desktop_model::TaskGroup;

use tole_rune_ui::ShellModel;

use crate::rows;

/// What a hook is given for one pump.
pub struct Frame<'a> {
    /// The app behind the window. Every call returns at once.
    pub source: &'a dyn Source,
    /// The shell's model, up to date with the app as of this pump.
    pub shell: &'a mut ShellModel,
    /// The app said something changed since the previous pump (the first pump
    /// always says so).
    pub changed: bool,
}

impl fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("changed", &self.changed)
            .field("section", &self.shell.state.section)
            .finish_non_exhaustive()
    }
}

/// One method per page. See the module docs.
pub trait PageHooks {
    /// The Approvals page: the queue in, the owner's decisions out
    /// (`Source::approvals`, `Source::approvals_call`).
    fn approvals(&mut self, frame: &mut Frame<'_>) {
        let _ = frame;
    }

    /// The Automations page: the list in, the toggles out
    /// (`Source::automations`, `Source::automations_call`).
    fn automations(&mut self, frame: &mut Frame<'_>) {
        let _ = frame;
    }

    /// The Skills and tools page: the page in, Refresh out
    /// (`Source::skills_page`, `Source::refresh_skills`).
    fn skills(&mut self, frame: &mut Frame<'_>) {
        let _ = frame;
    }

    /// The task page: the view of each open task in (`Source::open_tasks`,
    /// `Source::task_view`, which is what the model of the task page is derived
    /// from), the owner's commands out (`Source::task_call`: send, steer, stop,
    /// toggle a group, the viewport and the row heights), closing a task out
    /// (`Source::close_task`).
    fn tasks(&mut self, frame: &mut Frame<'_>) {
        let _ = frame;
    }

    /// The sidebar's task list. `None` is "not known" (the list reads as not
    /// known, never as empty). The default is the tasks open in this window,
    /// from `Source::open_tasks` and `Source::task_view`, once the serve is
    /// ready: the app has no session index yet, so this is the whole of what
    /// the app can say; override it when an index driver exists.
    fn groups(&mut self, frame: &mut Frame<'_>) -> Option<Vec<TaskGroup>> {
        let ready = frame.shell.serve.as_ref().is_some_and(|s| s.is_ready());
        ready.then(|| rows::open_task_groups(frame.source, &frame.shell.state))
    }

    /// The usage the rail's gauge draws. `None` is unknown (no gauge, never a
    /// gauge at zero). The default is unknown: the app reports usage per task,
    /// through the task page's view, and no rule yet picks the one the rail
    /// shows.
    fn usage(&mut self, frame: &mut Frame<'_>) -> Option<PanelUsage> {
        let _ = frame;
        None
    }
}

/// No page is connected: every hook is its default.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPages;

impl PageHooks for NoPages {}
