//! What the Approvals page keeps: the model's queue, and the little the page
//! itself remembers.
//!
//! The queue ([`ApprovalsState`]) is the model's: the Waiting and Decided
//! lists, the countdown, the expiry, the badge and the rule that an answer is
//! sent once. The page adds only what a view must remember between frames:
//! which card has its technical details open, the answers the owner gave that
//! the host has not taken yet, and the card whose last answer the host could
//! not send (the line goes when that card is no longer the one shown or no
//! longer answerable, and when the owner leaves the section). Nothing here decides a rule; each method hands the change to the
//! model's own reducer.

use std::collections::VecDeque;

use tole_desktop_model::approvals::{
    page_stops, ApprovalsState, DecisionIntent, PageStop, Standing, Tab,
};

/// The queue and the page's own state; a field of [`crate::ShellModel`].
#[derive(Debug, Clone, Default)]
pub struct ApprovalsPage {
    /// The model's queue. A host feeds it with `ShellModel::approvals_apply`.
    pub queue: ApprovalsState,
    /// Fetches of the whole list that failed in a row (the host's count).
    pub fetch_failures: u32,
    /// Tasks followed only by the periodic refresh (the host's count).
    pub parked: usize,
    details_for: Option<String>,
    refused: Option<String>,
    /// The card whose "Open the task" was pressed last: if the host could not
    /// open the task, the card says why under the link, for this card only.
    open_asked: Option<String>,
    decisions: VecDeque<DecisionIntent>,
}

impl ApprovalsPage {
    /// What the page says about its list: the badge, what is certain and what
    /// could not be read. An unknown list never reads as an empty one.
    pub fn standing(&self) -> Standing {
        Standing {
            badge: self.queue.waiting_badge(),
            waiting_at_least: self.queue.waiting_at_least(),
            refused: self.queue.refused(),
            fetch_failures: self.fetch_failures,
            parked: self.parked,
        }
    }

    /// The controls Tab visits, in the model's order (`page_stops`): the two
    /// tabs, the rows of the shown tab, then the selected card's own.
    pub fn stops(&self, now_ms: u64) -> Vec<PageStop> {
        let rows = self.queue.rows(self.queue.tab(), now_ms);
        page_stops(&rows, self.queue.selected_card(now_ms).as_ref())
    }

    /// The tab shown.
    pub fn tab(&self) -> Tab {
        self.queue.tab()
    }

    /// Whether the card `id` has its technical details open: they open for one
    /// card, and a different card starts closed.
    pub fn details_open(&self, id: &str) -> bool {
        self.details_for.as_deref() == Some(id)
    }

    pub(super) fn toggle_details(&mut self, id: &str) {
        let open = self.details_open(id);
        self.details_for = (!open).then(|| id.to_owned());
    }

    /// Closes the details of whichever card has them open: another card was
    /// picked, so nothing carries over to it, or back to this one.
    pub(super) fn close_details(&mut self) {
        self.details_for = None;
    }

    /// Whether the host could not send the answer of card `id` (the card then
    /// says that nothing was sent).
    pub fn refused(&self, id: &str) -> bool {
        self.refused.as_deref() == Some(id)
    }

    pub(super) fn set_refused(&mut self, id: Option<String>) {
        self.refused = id;
    }

    /// The owner is not on the page: nothing it said about a refused press
    /// comes back with them.
    pub(crate) fn forget_refusal(&mut self) {
        self.refused = None;
        self.open_asked = None;
    }

    /// Whether "Open the task" of card `id` was the last thing pressed on the
    /// page that asked the host to open a task.
    pub fn open_asked(&self, id: &str) -> bool {
        self.open_asked.as_deref() == Some(id)
    }

    pub(super) fn set_open_asked(&mut self, id: Option<String>) {
        self.open_asked = id;
    }

    /// The card the line "nothing was sent" is about, if there is one.
    pub(super) fn refused_id(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    pub(super) fn push_decision(&mut self, intent: DecisionIntent) {
        self.refused = None;
        self.decisions.push_back(intent);
    }

    pub(super) fn pop_decision(&mut self) -> Option<DecisionIntent> {
        self.decisions.pop_front()
    }

    /// Answers given and not yet taken by the host.
    pub fn pending_decisions(&self) -> usize {
        self.decisions.len()
    }
}
