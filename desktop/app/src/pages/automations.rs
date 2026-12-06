//! The Automations page: the driver's page in, the owner's presses out.
//!
//! The driver keeps the page (the rows, the scheduler line, the selection and
//! its history, the notice, the switch that waits for the serve), and the shell
//! model draws the model's mirror of it ([`AutomationsView`]); on every change
//! the mirror is replaced by the driver's view. A press is recorded by id by the
//! shell and taken here, oldest first, one call each: the switch, the pick and
//! the dismissal of the notice go to `Source::automations_call`. "Open in
//! Approvals" is not the driver's: the shell is already on the Approvals page and
//! the request is picked in its queue.
//!
//! A switch the app could not take (no serve, its inbox full) changes nothing
//! on the serve, so the page says so in the model's words
//! ([`Notice::NotReached`]); the driver knows nothing of it, so the hook keeps
//! the notice across the replacement until the owner dismisses it, uses a switch
//! that is taken, or leaves the page.

use tole_desktop::driver::automations::AutomationsView as DriverView;
use tole_desktop::ui::automations::AutomationsCall;
use tole_desktop_model::{AutomationsView, HistoryStanding, Notice, Section};
use tole_rune_ui::automations::AutomationsCall as Press;

use crate::hooks::Frame;

/// What the page keeps between two pumps.
#[derive(Debug, Default)]
pub struct Automations {
    stale: bool,
    shown: bool,
    /// A switch was refused as it was made: the notice the driver does not have.
    refused: Option<Notice>,
}

/// The driver's page as the model's mirror of it: the same fields.
pub fn model_view(view: DriverView) -> AutomationsView {
    AutomationsView {
        page: view.page,
        left_out: view.left_out,
        history: HistoryStanding {
            load: view.history.load,
            more_at_least: view.history.more_at_least,
            links_known: view.history.links_known,
        },
        toggling: view.toggling,
    }
}

impl Automations {
    /// Both directions, once per pump.
    pub fn run(&mut self, f: &mut Frame<'_>) {
        let took = self.out(f);
        let on_page = f.shell.state.section == Section::Automations;
        if !on_page {
            self.refused = None;
        }
        self.stale |= f.changed || (on_page && !self.shown);
        self.shown = on_page;
        // A pump that took a press waits for the driver's answer to it: its
        // view would show the page as it was before the press.
        if on_page && self.stale && !took {
            self.read(f);
            self.stale = false;
        }
    }

    fn out(&mut self, f: &mut Frame<'_>) -> bool {
        let mut took = false;
        while let Some(press) = f.shell.take_automations_call() {
            took = true;
            match press {
                Press::SetEnabled { id, enabled } => {
                    let call = AutomationsCall::SetEnabled {
                        id: id.as_str().to_owned(),
                        enabled,
                    };
                    self.refused = None;
                    if f.source.automations_call(call).is_err() {
                        self.refused = Some(Notice::NotReached);
                        f.shell.automations.page.notice = Some(Notice::NotReached);
                        f.dirty = true;
                    }
                }
                Press::Select(id) => {
                    // A pick the app cannot take leaves the page's own pick; the
                    // next view of the driver puts the real one back.
                    let _ = f
                        .source
                        .automations_call(AutomationsCall::Select(id.as_str().to_owned()));
                }
                Press::DismissNotice => {
                    self.refused = None;
                    let _ = f.source.automations_call(AutomationsCall::DismissNotice);
                }
                Press::OpenInApprovals(request) => {
                    // The Approvals page has read its queue this pump (its hook
                    // runs first, and the section is already Approvals).
                    f.shell.select_approval(&request);
                    f.dirty = true;
                }
            }
        }
        took
    }

    fn read(&mut self, f: &mut Frame<'_>) {
        let mut view = model_view(f.source.automations());
        if view.page.notice.is_none() {
            view.page.notice = self.refused.clone();
        }
        f.shell.set_automations(view);
        f.dirty = true;
    }
}
