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
//! Every method has an empty default, so a page with no connection changes
//! nothing and costs nothing ([`NoPages`] is all defaults, and is what a test
//! that wants no page names). [`Pages`](crate::pages::Pages) connects the six
//! pages and the sidebar's list, one module each, and is what the window opens
//! with. A hook runs on the
//! window's thread and must return at once (the `Source` calls are made to), and
//! it should read `frame.shell.state.section` to read only the page that is
//! shown. A hook that changes the model on a pump where nothing changed says so
//! in [`Frame::dirty`], or the window would not draw it.
//!
//! Two hooks have a default that is not empty, because the shell needs their
//! value before any page exists: [`PageHooks::groups`] (the sidebar's task
//! list) and [`PageHooks::usage`] (the rail's gauge). The six page hooks run on
//! every pump (a page drains its presses on the frame they were made in).
//! `groups` runs only when the app said something changed. `usage` runs on every
//! pump, after the page hooks, because the gauge is about the page that is shown
//! and a tab pressed changes that without the app saying anything; an answer
//! that differs from the shell's value replaces it and draws again.
//! Both answers replace the shell's value. [`PageHooks::reads`] (how each list
//! was last read, for the moments) runs only when the app said something
//! changed.

use std::fmt;

use tole_desktop::ui::Source;
use tole_desktop_model::task::PanelUsage;
use tole_desktop_model::{IndexGroups, Reads};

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
    /// The host's clock, milliseconds since the Unix epoch, read once for this
    /// pump: what a page judges time by (the model's own clock, `shell.now_ms`,
    /// only moves once a minute and after the hooks).
    pub now_ms: u64,
    /// A hook sets this when it changed a model value the shell draws on a pump
    /// where `changed` is false (it took a press and the app refused it, or the
    /// owner went to a page that has to be read first): the window then draws
    /// again. A pump with `changed` draws anyway.
    pub dirty: bool,
}

impl fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("changed", &self.changed)
            .field("now_ms", &self.now_ms)
            .field("dirty", &self.dirty)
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

    /// The Discussions page: the view in, the owner's calls out
    /// (`Source::discussions`, `Source::discussions_call`).
    fn discussions(&mut self, frame: &mut Frame<'_>) {
        let _ = frame;
    }

    /// The Skills and tools page: the page in, Refresh out
    /// (`Source::skills_page`, `Source::refresh_skills`).
    fn skills(&mut self, frame: &mut Frame<'_>) {
        let _ = frame;
    }

    /// The Settings pages: the three reads in, Read again out
    /// (`Source::settings_read`, `Source::refresh_settings`).
    fn settings(&mut self, frame: &mut Frame<'_>) {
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

    /// The sidebar's task list, with what the list is worth (the model's
    /// [`IndexGroups`]: the groups never come without their note, and the host
    /// puts both in the shell). `None` is "not known" (the list reads as not
    /// known, never as empty). The default is the tasks open in this window,
    /// from `Source::open_tasks` and `Source::task_view`, once the serve is
    /// ready, as the model groups a list nobody read (only these tasks, with
    /// the note that says so; `None` when none is open): the whole of what a
    /// host with no session index can say. [`Pages`](crate::pages::Pages)
    /// overrides it with the index (`Source::session_index`) and these tasks
    /// laid over it.
    fn groups(&mut self, frame: &mut Frame<'_>) -> Option<IndexGroups> {
        let ready = frame.shell.serve.as_ref().is_some_and(|s| s.is_ready());
        if !ready {
            return None;
        }
        rows::open_task_groups(frame.source, &frame.shell.state)
    }

    /// The usage the rail's gauge draws. `None` is unknown (no gauge, never a
    /// gauge at zero). The default is unknown; [`Pages`](crate::pages::Pages)
    /// gives the context fullness of the task in the main area, which the app
    /// reads from the serve's status of that session.
    fn usage(&mut self, frame: &mut Frame<'_>) -> Option<PanelUsage> {
        let _ = frame;
        None
    }

    /// How each list was last read, for the first-setup and recovery moments
    /// (the model's [`Reads`]). Called only on a pump where the app said
    /// something changed, never on a quiet one, so it may ask the drivers for
    /// what they hold. A source the host cannot report is left out of the
    /// answer, never guessed. The default reports nothing, which no moment
    /// reads as a failure.
    fn reads(&mut self, frame: &mut Frame<'_>) -> Reads {
        let _ = frame;
        Reads::none()
    }
}

/// No page is connected: every hook is its default.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPages;

impl PageHooks for NoPages {}
