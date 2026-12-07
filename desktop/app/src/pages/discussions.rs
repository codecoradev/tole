//! The Discussions page: the driver's view in, the owner's presses out.
//!
//! The driver keeps the page's data (the list, the helpers, the open
//! discussion and what became of the last cost check, start and stop), and the
//! shell model draws the model's page from it; on every change the page adopts
//! the driver's view whole ([`ShellModel::set_discussions`]). A press is
//! recorded by the shell and taken here, oldest first, one call each, and goes
//! to `Source::discussions_call` once.
//!
//! Starting a discussion spends tokens, so two rules matter here. A call is
//! taken from the shell exactly once and handed over exactly once: this hook
//! never retries one, and never sends a call it did not take. And a call the
//! app cannot take (no serve, its inbox full) goes back to the model at once
//! ([`ShellModel::discussions_call_refused`]), which frees what the press
//! locked and says in its own words that nothing was sent.
//!
//! The driver follows one discussion at a time (it reads the open one every few
//! seconds). When the owner leaves the page the hook tells it to stop following,
//! and when they come back to a report it asks for that one again, so a closed
//! page does not keep reading a discussion nobody looks at. The list is read
//! on the driver's own timer either way: the rail's count needs it.

use tole_desktop_model::discussions::{DiscussionsCall, Pane};
use tole_desktop_model::Section;

use crate::hooks::Frame;

/// What the page keeps between two pumps.
#[derive(Debug, Default)]
pub struct Discussions {
    stale: bool,
    shown: bool,
}

impl Discussions {
    /// Both directions, once per pump.
    pub fn run(&mut self, f: &mut Frame<'_>) {
        f.shell.discussions_clock(f.now_ms);
        let took = self.out(f);
        let on_page = f.shell.state.section == Section::Discussions;
        self.stale |= f.changed || (on_page && !self.shown);
        if on_page != self.shown {
            self.follow(f, on_page);
        }
        self.shown = on_page;
        // A pump that took a press waits for the driver's answer to it: its
        // view would show the page as it was before the press.
        if on_page && self.stale && !took {
            f.shell.set_discussions(f.source.discussions());
            // The page may follow what it adopted (a discussion that just
            // started opens on its report): hand that over now.
            self.out(f);
            f.dirty = true;
            self.stale = false;
        }
    }

    /// The owner left the page, or came back to it: the driver follows the
    /// open discussion only while it is looked at.
    fn follow(&mut self, f: &mut Frame<'_>, on_page: bool) {
        let call = if !on_page {
            DiscussionsCall::Select(None)
        } else if let Pane::Report(id) = &f.shell.discussions.page.pane {
            DiscussionsCall::Select(Some(id.clone()))
        } else {
            return;
        };
        // Best effort: a refused follow leaves the driver as it was, which
        // costs a read and changes nothing the owner decided.
        let _ = f.source.discussions_call(call);
    }

    /// Every press the shell holds, to the app, once each.
    fn out(&mut self, f: &mut Frame<'_>) -> bool {
        let mut took = false;
        while let Some(call) = f.shell.take_discussions_call() {
            took = true;
            if f.source.discussions_call(call.clone()).is_err() {
                f.shell.discussions_call_refused(&call);
                f.dirty = true;
            }
        }
        took
    }
}
