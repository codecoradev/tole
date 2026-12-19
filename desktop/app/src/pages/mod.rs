//! The six pages and the sidebar's list connected to the app: [`Pages`], the
//! [`PageHooks`] of the live window.
//!
//! One small module per page, each a struct of its own with one `run` method
//! that does both directions of the page (see [`crate::hooks`]):
//!
//! - [`approvals`]: the driver's queue in (a copy of its model, which the page
//!   draws from), the owner's answers out, once each;
//! - [`automations`]: the driver's page in, the switch, the pick and the
//!   notice's dismissal out;
//! - [`discussions`]: the driver's view in, the list, the cost check, the start,
//!   stop and resume out, once each;
//! - [`settings`]: the three reads in, Read again out;
//! - [`skills`]: the driver's page in, Refresh out;
//! - [`tasks`]: the open tasks and the view of each in, the calls of the task
//!   page and the tabs that were closed out ([`task_view`] turns the driver's
//!   view into the model's);
//! - [`reads`]: how each list was last read, for the first-setup and recovery
//!   moments (taken only when the app said something changed);
//! - [`groups`]: the sidebar's list of tasks, the session index with the open
//!   tasks laid over it (the model groups and orders it).
//!
//! The rail's gauge ([`PageHooks::usage`]) is [`usage`]: the usage of the task
//! in the main area, as the app read it from the serve; unknown when none is
//! shown, when the app has not read it, or when it cannot be told.
//!
//! The rules are the pattern every page follows:
//!
//! - **Out first, every pump.** A press is taken from the shell model on the
//!   frame it was made in, and handed to the app once. A call the app cannot
//!   take (no serve, a full inbox) is told to the model at once, in the model's
//!   own words for it; nothing here words a refusal.
//! - **In only when it can have changed, and only for the page that is shown.**
//!   The app's change signal (`Frame::changed`) is latched, so a change that
//!   arrives while another page is shown is read when its page is opened. A
//!   page that was just opened is read before it is drawn.
//! - **The app is the authority.** What the driver says replaces what the shell
//!   model holds of the page; what only the window knows (the tab and the card
//!   picked on the Approvals page, a notice about a call that did not leave)
//!   is kept across the replacement, and a pick is also told to the driver.
//! - **Nothing from outside is drawn raw.** The driver's rows were cleaned by
//!   the model when it took them in (`printable`, `clean_text`); a task id that
//!   is not the serve's own form never becomes a tab (`TaskPage::set_open`).

pub mod approvals;
pub mod automations;
pub mod discussions;
pub mod groups;
pub mod reads;
pub mod settings;
pub mod skills;
pub mod task_view;
pub mod tasks;
pub mod usage;

use tole_desktop_model::task::PanelUsage;
use tole_desktop_model::{IndexGroups, Reads};

use crate::hooks::{Frame, PageHooks};

/// The pages of the live window, each connected to the app, the sidebar's
/// task list and the rail's gauge.
#[derive(Debug, Default)]
pub struct Pages {
    approvals: approvals::Approvals,
    automations: automations::Automations,
    discussions: discussions::Discussions,
    groups: groups::Groups,
    settings: settings::Settings,
    skills: skills::Skills,
    tasks: tasks::Tasks,
}

impl Pages {
    /// All six pages and the sidebar's list, connected.
    pub fn new() -> Pages {
        Pages::default()
    }
}

impl PageHooks for Pages {
    fn approvals(&mut self, frame: &mut Frame<'_>) {
        self.approvals.run(frame);
    }

    fn automations(&mut self, frame: &mut Frame<'_>) {
        self.automations.run(frame);
    }

    fn discussions(&mut self, frame: &mut Frame<'_>) {
        self.discussions.run(frame);
    }

    fn settings(&mut self, frame: &mut Frame<'_>) {
        self.settings.run(frame);
    }

    fn skills(&mut self, frame: &mut Frame<'_>) {
        self.skills.run(frame);
    }

    fn tasks(&mut self, frame: &mut Frame<'_>) {
        self.tasks.run(frame);
    }

    fn groups(&mut self, frame: &mut Frame<'_>) -> Option<IndexGroups> {
        self.groups.run(frame)
    }

    fn usage(&mut self, frame: &mut Frame<'_>) -> Option<PanelUsage> {
        usage::of_shown_task(frame)
    }

    fn reads(&mut self, frame: &mut Frame<'_>) -> Reads {
        reads::of(frame)
    }
}
