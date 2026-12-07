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
//!
//! The clock an answer is judged by is the latest time the host has told the
//! page: every action that carries a time (a frame, a list, a failed call, a
//! tick) moves it forward, never back, so it is current from the first
//! action and not only from the first tick. Between two such actions it can
//! lag by the tick's own period (5 s); an answer let through in that gap is
//! still the serve's to accept, and the serve is the authority on expiry.

use tole_desktop_model::approvals::{ApprovalsAction, Decision, DecisionIntent, Tab};
use tole_desktop_model::task::{card_id, is_session_id};
use tole_desktop_model::{Action, Section};

use crate::model::ShellModel;

/// The time an action carries, when it carries one.
fn time_of(action: &ApprovalsAction) -> Option<u64> {
    match action {
        ApprovalsAction::Requested(_, at)
        | ApprovalsAction::Resolved(_, at)
        | ApprovalsAction::Snapshot(_, _, _, at)
        | ApprovalsAction::Tick(at)
        | ApprovalsAction::AnswerFailed(_, _, at) => Some(*at),
        _ => None,
    }
}

impl ShellModel {
    /// Gives the queue one action (a frame, a list, a failed fetch) and sets
    /// the rail's count from it. `true` when something the page shows changed.
    pub fn approvals_apply(&mut self, action: ApprovalsAction) -> bool {
        if let Some(at) = time_of(&action) {
            self.now_ms = self.now_ms.max(at);
        }
        let changed = self.approvals.queue.apply(action);
        self.sync_approvals_badge();
        self.settle_refusal();
        changed
    }

    /// The line "nothing was sent" is true only of the card it was said for,
    /// while that card is the one shown and can still be answered (a request
    /// that expired, or was decided elsewhere, has no buttons to try again). A
    /// task in the main area hides the page, so the card is not shown then.
    pub(crate) fn settle_refusal(&mut self) {
        let now = self.now_ms;
        let Some(id) = self.approvals.refused_id() else {
            return;
        };
        // The card is shown on the page (the picked one) or in the task in the
        // main area (the first request of that task that waits).
        let shown = match self.task.shown() {
            Some(task) => card_id(&self.approvals.queue, task),
            None => (self.state.section == Section::Approvals)
                .then(|| self.approvals.queue.selected().map(str::to_owned))
                .flatten(),
        };
        let holds = shown.as_deref() == Some(id)
            && self
                .approvals
                .queue
                .card(id, now)
                .is_some_and(|c| c.answerable());
        if !holds {
            self.approvals.set_refused(None);
        }
    }

    /// Time passed: the host's clock moves on to `now_ms` (never back: a late
    /// tick leaves it), and the queue lets the
    /// requests whose 900 s ran out expire. Call it at least every 5 s.
    pub fn approvals_tick(&mut self, now_ms: u64) -> bool {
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
        self.settle_refusal();
    }

    /// The call of an answer failed after it was sent (`true`: a 409, someone
    /// answered first). The model decides what the request is now.
    pub fn approval_answer_failed(&mut self, id: &str, conflict: bool) {
        let now = self.now_ms;
        self.approvals_apply(ApprovalsAction::AnswerFailed(id.to_owned(), conflict, now));
    }

    /// "Open in Approvals" on the card a task shows: the page opens on the
    /// Waiting tab with that request picked (the task stays open behind it).
    pub fn open_in_approvals(&mut self, id: &str) {
        self.dispatch(Action::SelectSection(Section::Approvals));
        self.select_approvals_tab(Tab::Waiting);
        self.select_approval(id);
    }

    /// "Open the task" on a card of the page: the task of that request takes
    /// the main area. A task that is open shows at once; any other is the
    /// host's to open (as for a task row of the sidebar), and if it cannot the
    /// card says why (`start_problem`, in the model's words). A request with
    /// no task here (a helper's) or an id outside the serve's own form opens
    /// nothing.
    pub fn open_approval_task(&mut self, id: &str) {
        let now = self.now_ms;
        let session = self
            .approvals
            .queue
            .card(id, now)
            .and_then(|c| c.session_id);
        let Some(session) = session.filter(|s| is_session_id(s)) else {
            return;
        };
        self.approvals.set_open_asked(Some(id.to_owned()));
        self.request_open(&session);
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
            self.approvals.set_open_asked(None);
            self.approvals.close_details();
        }
    }

    /// "Show technical details" or "Hide technical details" of card `id`.
    pub fn toggle_approval_details(&mut self, id: &str) {
        self.approvals.toggle_details(id);
    }
}
