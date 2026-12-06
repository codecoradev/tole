//! The Approvals page: the driver's queue in, the owner's answers out.
//!
//! The page draws from a queue of its own (`ShellModel::approvals`, the model's
//! `ApprovalsState`), and the driver keeps the real one: it follows the serve's
//! streams, fetches the list, sends the answers and ticks the clock. They are
//! the same model; the driver's is the authority, so on every change the page's
//! queue is **replaced** by a copy of the driver's (`Source::approvals_state`)
//! and nothing is replayed.
//!
//! What only the window knows survives the replacement: the tab and the card
//! the owner picked (and a card that is gone is not replaced by another, the
//! model's rule that a selection never jumps), the card whose details are open
//! and the line "nothing was sent" live in the page, not in the queue. A tab or
//! a pick is also told to the driver, so its selection follows the window's.
//!
//! An answer goes out once: the shell model lets a press through only while the
//! request waits and is in time (`ShellModel::answer_approval`), the hook hands
//! what it took to `Source::approvals_call`, and the driver checks the model
//! again before it sends. An answer the app cannot take (no serve behind the
//! window, its inbox full) is `approval_not_sent`: the request waits again and
//! its card says so. An answer that was sent and failed, or lost to a 409, is
//! the driver's to apply (`AnswerFailed`): the next copy of its queue says what
//! the request is now, so `approval_answer_failed` is not called here (it would
//! apply the same failure a second time).
//!
//! A pump that took an answer does not replace the queue: the driver has not
//! seen it yet, and its copy would show the request as waiting for a moment.
//! The change the driver makes of it raises the signal, and the next pump
//! reads it.

use tole_desktop::ui::approvals::ApprovalsCall;
use tole_desktop_model::approvals::{ApprovalsAction, Tab};
use tole_desktop_model::Section;

use crate::hooks::Frame;

/// What the page keeps between two pumps.
#[derive(Debug, Default)]
pub struct Approvals {
    /// The driver may have said something the page has not read yet.
    stale: bool,
    /// The page was shown on the last pump.
    shown: bool,
    /// The tab and the pick the driver was last told.
    synced: (Tab, Option<String>),
}

impl Approvals {
    /// Both directions, once per pump.
    pub fn run(&mut self, f: &mut Frame<'_>) {
        let took = self.out(f);
        let on_page = f.shell.state.section == Section::Approvals;
        self.stale |= f.changed || (on_page && !self.shown);
        self.shown = on_page;
        if !on_page {
            return;
        }
        if self.stale && !took {
            self.read(f);
            self.stale = false;
        }
        // Time reaches the page between the driver's changes too: a request
        // whose wait ran out is Decided before it can be answered.
        if f.shell.approvals_tick(f.now_ms) {
            f.dirty = true;
        }
    }

    /// The owner's presses to the app. Whether an answer was taken.
    fn out(&mut self, f: &mut Frame<'_>) -> bool {
        self.tell_picks(f);
        let mut took = false;
        while let Some(intent) = f.shell.take_approval_decision() {
            took = true;
            let call = ApprovalsCall::Decide {
                id: intent.id.clone(),
                decision: intent.decision,
            };
            if f.source.approvals_call(call).is_err() {
                f.shell.approval_not_sent(&intent);
                f.dirty = true;
            }
        }
        took
    }

    /// A tab or a card the owner picked since the driver was last told. A call
    /// the app refuses is dropped: the page's own pick stands, and the next
    /// copy of the queue keeps it.
    fn tell_picks(&mut self, f: &Frame<'_>) {
        let queue = &f.shell.approvals.queue;
        let now = (queue.tab(), queue.selected().map(str::to_owned));
        if now.0 != self.synced.0 {
            let _ = f.source.approvals_call(ApprovalsCall::SelectTab(now.0));
        }
        if now.1 != self.synced.1 {
            let _ = f
                .source
                .approvals_call(ApprovalsCall::Select(now.1.clone()));
        }
        self.synced = now;
    }

    /// The page's queue becomes the driver's, keeping the window's own tab and
    /// pick, and the page's counts of what the driver could not read.
    fn read(&mut self, f: &mut Frame<'_>) {
        let queue = &f.shell.approvals.queue;
        let tab = queue.tab();
        let picked = queue.selected().map(str::to_owned);
        let mut fresh = f.source.approvals_state();
        if fresh.tab() != tab {
            fresh.apply(ApprovalsAction::SelectTab(tab));
        }
        if let Some(id) = picked {
            if fresh.selected() != Some(id.as_str()) {
                fresh.apply(ApprovalsAction::Select(Some(id.clone())));
                if fresh.selected() != Some(id.as_str()) {
                    // The card the owner read is gone: no card, not another.
                    fresh.apply(ApprovalsAction::Select(None));
                }
            }
        }
        self.synced = (fresh.tab(), fresh.selected().map(str::to_owned));
        let view = f.source.approvals();
        let page = &mut f.shell.approvals;
        page.fetch_failures = view.fetch_failures;
        page.parked = view.parked_sessions.len();
        page.queue = fresh;
        // The rail's count follows the queue, and the line "nothing was sent"
        // is settled against the card that is shown now.
        f.shell.approvals_tick(f.now_ms);
        f.dirty = true;
    }
}
