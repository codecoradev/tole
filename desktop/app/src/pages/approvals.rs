//! The Approvals page and the card of a task: the driver's queue in, the
//! owner's answers out.
//!
//! The card a task shows (`ShellModel` draws it from the same queue, for the
//! first request of that task that waits) is answered through this same path:
//! one queue, one `take_approval_decision`, one in-flight rule, so a press in
//! the task and a press on the page cannot both send. The queue is read while
//! the page or a task is shown.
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
//! **An answer in flight.** `Handle::decide` only queues the answer in the
//! driver's inbox, so until the driver has applied it its copy still shows the
//! request as waiting, and a read of that copy would offer the buttons again
//! for a request the owner already answered. The rule: once an answer is
//! handed over, the page's queue is not replaced from the driver until the
//! driver signals a change *after* the hand-over (a signal read on the pump
//! that hands the answer over predates it). The driver applies the answer and
//! signals, so that change carries the word of the driver: the request
//! answered, decided, or waiting again because the call failed. The wait is
//! bounded, so a driver that never changes (the answer was lost) cannot freeze
//! the page: [`GRACE_MS`] of the host's clock after the hand-over the page
//! reads the driver's copy whatever it said. A refused answer
//! (`approval_not_sent`) was never handed over and holds nothing. What the
//! rule cannot tell is a signal that is not the driver's reply to the answer (a
//! new request) arriving in the few milliseconds before it is applied: that
//! copy is read, and the driver's own gate still sends nothing twice.

use tole_desktop::ui::approvals::ApprovalsCall;
use tole_desktop_model::approvals::{ApprovalsAction, Tab};
use tole_desktop_model::Section;

use crate::hooks::Frame;

/// How long, by the host's clock, the page waits for the driver to say it has
/// applied an answer. The driver does so within a frame or two; this is for
/// the answer that never comes.
pub const GRACE_MS: u64 = 30_000;

/// What the page keeps between two pumps.
#[derive(Debug, Default)]
pub struct Approvals {
    /// The driver may have said something the page has not read yet.
    stale: bool,
    /// The host's clock when an answer was handed over that the driver has not
    /// signalled a change after yet, oldest first.
    in_flight: Vec<u64>,
    /// The page, or a task with a card, was shown on the last pump.
    shown: bool,
    /// The tab and the pick the driver was last told.
    synced: (Tab, Option<String>),
}

impl Approvals {
    /// Both directions, once per pump.
    pub fn run(&mut self, f: &mut Frame<'_>) {
        // The answers of earlier pumps are the ones a signal can be the reply
        // to; the ones taken now are handed over after it.
        let earlier = self.in_flight.len();
        self.out(f);
        if f.changed {
            self.in_flight.drain(..earlier);
        }
        // A clock that went back past the hand-over also ends the wait: the
        // grace could not be measured, and a hold must never outlast it.
        let waited = |at: &u64| f.now_ms < *at || f.now_ms - *at >= GRACE_MS;
        if self.in_flight.first().is_some_and(waited) {
            self.in_flight.clear();
            self.stale = true;
        }
        // The queue is read while its cards can be seen: on the page, and in a
        // task, which shows the card of its own request from the same queue.
        let on_page = f.shell.state.section == Section::Approvals;
        let watching = on_page || f.shell.task.shown().is_some();
        self.stale |= f.changed || (watching && !self.shown);
        self.shown = watching;
        if !watching {
            return;
        }
        if self.stale && self.in_flight.is_empty() {
            self.read(f);
            self.stale = false;
        }
        // Time reaches the page between the driver's changes too: a request
        // whose wait ran out is Decided before it can be answered.
        if f.shell.approvals_tick(f.now_ms) {
            f.dirty = true;
        }
    }

    /// The owner's presses to the app.
    fn out(&mut self, f: &mut Frame<'_>) {
        self.tell_picks(f);
        while let Some(intent) = f.shell.take_approval_decision() {
            let call = ApprovalsCall::Decide {
                id: intent.id.clone(),
                decision: intent.decision,
            };
            if f.source.approvals_call(call).is_err() {
                f.shell.approval_not_sent(&intent);
                f.dirty = true;
            } else {
                self.in_flight.push(f.now_ms);
            }
        }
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
