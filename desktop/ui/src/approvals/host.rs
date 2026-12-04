//! The presses of the Approvals page and what the host feeds it, on
//! [`ShellModel`].
//!
//! A press goes to the model's own reducer and rules: an answer is
//! `ApprovalsState::answer`, which refuses a request that is not waiting, is
//! being answered or ran out of time, so a second press sends nothing and a
//! stale one never allows anything. What the model lets through is kept as a
//! [`DecisionIntent`] the host takes once with
//! [`ShellModel::take_approval_decision`], as it takes `take_start`. If the
//! host cannot send it, it says so ([`ShellModel::approval_not_sent`]) and the
//! request waits again, with a line on its card that nothing was sent.
//!
//! The host feeds the queue with [`ShellModel::approvals_apply`] (the frames
//! and lists of the serve, as the model's actions) and moves the clock with
//! [`ShellModel::approvals_tick`]; the rail's count is set from the queue
//! after each, so it can never disagree with the page.

use tole_desktop_model::approvals::{ApprovalsAction, Decision, DecisionIntent, Tab};
use tole_desktop_model::Action;

use crate::model::ShellModel;

impl ShellModel {
    /// Gives the queue one action (a frame, a list, a failed fetch) and sets
    /// the rail's count from it. `true` when something the page shows changed.
    pub fn approvals_apply(&mut self, action: ApprovalsAction) -> bool {
        let changed = self.approvals.queue.apply(action);
        self.sync_approvals_badge();
        changed
    }

    /// Time passed: the host's clock moves to `now_ms`, and the queue lets the
    /// requests whose 900 s ran out expire. Call it at least every 5 s.
    pub fn approvals_tick(&mut self, now_ms: u64) -> bool {
        self.now_ms = now_ms;
        self.approvals_apply(ApprovalsAction::Tick(now_ms))
    }

    /// The rail's count from the queue: a number only when the whole list is
    /// known, the unknown mark otherwise, never a zero that is a guess.
    pub fn sync_approvals_badge(&mut self) {
        let badge = self.approvals.queue.waiting_badge();
        self.dispatch(Action::SetApprovalsPending(badge));
    }

    /// A button of the card `id` was pressed. The model decides whether it
    /// counts; what it lets through waits for the host.
    pub fn answer_approval(&mut self, id: &str, decision: Decision) {
        let now = self.now_ms;
        if let Ok(intent) = self.approvals.queue.answer(id, decision, now) {
            self.approvals.push_decision(intent);
        }
        // An answer past its time moved the request to Decided.
        self.sync_approvals_badge();
    }

    /// The owner's answers the host has not sent yet, oldest first, once each.
    pub fn take_approval_decision(&mut self) -> Option<DecisionIntent> {
        self.approvals.pop_decision()
    }

    /// The host could not send this answer at all (no serve behind the window,
    /// its inbox full): nothing was sent, the request waits again while it is
    /// in time, and its card says so.
    pub fn approval_not_sent(&mut self, intent: &DecisionIntent) {
        let now = self.now_ms;
        self.approvals_apply(ApprovalsAction::AnswerFailed(intent.id.clone(), false, now));
        self.approvals.set_refused(Some(intent.id.clone()));
    }

    /// The call of an answer failed after it was sent (`true`: a 409, someone
    /// answered first). The model decides what the request is now.
    pub fn approval_answer_failed(&mut self, id: &str, conflict: bool) {
        let now = self.now_ms;
        self.approvals_apply(ApprovalsAction::AnswerFailed(id.to_owned(), conflict, now));
    }

    /// A row of the list was pressed.
    pub fn select_approval(&mut self, id: &str) {
        let before = self.picked();
        self.approvals_apply(ApprovalsAction::Select(Some(id.to_owned())));
        self.details_follow(before);
    }

    /// A tab of the list was pressed.
    pub fn select_approvals_tab(&mut self, tab: Tab) {
        let before = self.picked();
        self.approvals_apply(ApprovalsAction::SelectTab(tab));
        self.details_follow(before);
    }

    fn picked(&self) -> Option<String> {
        self.approvals.queue.selected().map(str::to_owned)
    }

    /// Technical details are open for one card: a different pick closes them.
    fn details_follow(&mut self, before: Option<String>) {
        if self.picked() != before {
            self.approvals.close_details();
        }
    }

    /// "Show technical details" or "Hide technical details" of card `id`.
    pub fn toggle_approval_details(&mut self, id: &str) {
        self.approvals.toggle_details(id);
    }
}
