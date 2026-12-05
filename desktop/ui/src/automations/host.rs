//! How a press on the Automations page changes the shell model.
//!
//! One method per kind of press, in the style of `ShellModel::request_start`:
//! the press is recorded for the host to take (`take_automations_call`), by id,
//! and nothing is decided here. The two changes that are the model's own and
//! need no serve are made at once: the selection (the model's
//! `AutomationsView::select`, which starts reading the history) and dismissing
//! the notice. The switch is never moved by a press: it moves when the serve
//! answers.
//!
//! Presses queue: each is one call, and the host takes them oldest first with
//! `take_automations_call`, so two presses between two looks of the host are
//! two calls and neither replaces the other. The queue holds at most
//! [`MAX_PENDING_CALLS`]; a host that has not taken that many is not taking
//! any, and the oldest call is dropped to keep the owner's latest presses.

use tole_desktop_model::{
    Action, AutomationId, AutomationsView, Section, ToggleDecision, ToggleIntent,
};

use super::AutomationsCall;
use crate::model::ShellModel;

/// The most calls kept for the host (the oldest is dropped past it). Far more
/// than an owner presses between two looks of a host that is running, so
/// reaching it means the host takes none.
pub const MAX_PENDING_CALLS: usize = 32;

impl ShellModel {
    fn push_automations_call(&mut self, call: AutomationsCall) {
        if self.automations_calls.len() >= MAX_PENDING_CALLS {
            self.automations_calls.pop_front();
        }
        self.automations_calls.push_back(call);
    }

    /// The page as the host's driver gives it now. The rail's count follows:
    /// the number that are on for a list that was read, the unknown mark
    /// otherwise (`AutomationsView::badge`).
    pub fn set_automations(&mut self, view: AutomationsView) {
        let badge = view.badge();
        self.automations = view;
        self.dispatch(Action::SetAutomationsOn(badge));
    }

    /// The switch of a row was used: ask for the other state than the one the
    /// serve last reported. What it comes to is the model's rule
    /// (`AutomationsView::toggle_decision`), not decided here: nothing is asked
    /// for a row that is gone, nor while another switch is waiting for its
    /// answer. A resume the model blocks (a job awaiting the owner's review, a
    /// plan-mode server) puts the model's notice on the page at once and is
    /// still recorded, so the host's own page, which applies the same rule,
    /// carries the notice on.
    pub fn automations_switch(&mut self, id: &AutomationId) {
        let intent = match self.automations.toggle_decision(id) {
            ToggleDecision::Ignored => return,
            ToggleDecision::Blocked { intent, notice } => {
                self.automations.page.notice = Some(notice);
                intent
            }
            ToggleDecision::Send(intent) => intent,
        };
        self.push_automations_call(AutomationsCall::SetEnabled {
            id: id.clone(),
            enabled: intent == ToggleIntent::Resume,
        });
    }

    /// A row was picked: the model selects it (the history starts reading, or
    /// is read again for the row that is open) and the host is asked to read
    /// it.
    pub fn automations_select(&mut self, id: &AutomationId) {
        if self.automations.select(id) {
            self.push_automations_call(AutomationsCall::Select(id.clone()));
        }
    }

    /// The notice under the table was dismissed.
    pub fn automations_dismiss(&mut self) {
        self.automations.page.dismiss_notice();
        self.push_automations_call(AutomationsCall::DismissNotice);
    }

    /// "Open in Approvals": the shell goes to the Approvals page and the host
    /// is asked to pick the request there. A request that is no longer
    /// waiting is that page's to say.
    pub fn automations_open_approval(&mut self, approval: &str) {
        self.dispatch(Action::SelectSection(Section::Approvals));
        self.push_automations_call(AutomationsCall::OpenInApprovals(approval.to_owned()));
    }

    /// The owner's oldest press on the page the host has not taken, once; the
    /// next call is the next press.
    pub fn take_automations_call(&mut self) -> Option<AutomationsCall> {
        self.automations_calls.pop_front()
    }

    /// Presses on the page not yet taken by the host.
    pub fn pending_automations_calls(&self) -> usize {
        self.automations_calls.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::{Load, Notice, RawJob, Scheduler, Switch};

    fn job(id: &str, state: &str) -> RawJob {
        RawJob {
            id: id.into(),
            name: format!("job {id}"),
            schedule: "0 2 * * *".into(),
            timezone: "UTC".into(),
            state: state.into(),
            next_run: (state == "active").then_some(1_000),
            next: "2026-11-22 02:00 UTC".into(),
            last: None,
            missed: 0,
            blocked: 0,
            created_by: "cli".into(),
            awaiting_review: false,
            folder: None,
        }
    }

    fn shell() -> ShellModel {
        let mut m = ShellModel::default();
        let mut view = AutomationsView::default();
        view.page.loaded(
            vec![job("on", "active"), job("off", "paused")],
            Scheduler::new(true, Some("serve")),
        );
        m.set_automations(view);
        m
    }

    #[test]
    fn the_rail_count_follows_the_view_and_an_unread_list_is_the_unknown_mark() {
        let mut m = shell();
        assert_eq!(m.state.badge(Section::Automations), Some(1));
        m.set_automations(AutomationsView::default());
        assert!(m.state.badge_unknown(Section::Automations));
    }

    #[test]
    fn a_switch_asks_for_the_other_state_by_id_and_changes_nothing_itself() {
        let mut m = shell();
        m.automations_switch(&AutomationId::new("on"));
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::SetEnabled {
                id: AutomationId::new("on"),
                enabled: false
            })
        );
        m.automations_switch(&AutomationId::new("off"));
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::SetEnabled {
                id: AutomationId::new("off"),
                enabled: true
            })
        );
        let rows = &m.automations.page.rows;
        assert_eq!(rows[0].switch, Switch::On, "only the serve moves it");
        assert_eq!(m.take_automations_call(), None, "taken once");
    }

    #[test]
    fn nothing_is_asked_for_a_row_that_is_gone_or_while_a_switch_waits() {
        let mut m = shell();
        m.automations_switch(&AutomationId::new("missing"));
        assert_eq!(m.take_automations_call(), None);
        m.automations.toggling = Some(AutomationId::new("on"));
        m.automations_switch(&AutomationId::new("off"));
        assert_eq!(m.take_automations_call(), None);
        m.automations_select(&AutomationId::new("missing"));
        assert_eq!(m.take_automations_call(), None);
    }

    #[test]
    fn picking_a_row_selects_it_and_starts_reading_its_history() {
        let mut m = shell();
        m.automations.history.load = Load::Ready;
        m.automations_select(&AutomationId::new("off"));
        assert_eq!(m.automations.page.selected, Some(AutomationId::new("off")));
        assert_eq!(m.automations.history.load, Load::Loading);
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::Select(AutomationId::new("off")))
        );
    }

    #[test]
    fn dismissing_clears_the_notice_and_tells_the_host() {
        let mut m = shell();
        let _ = m.automations.page.request_toggle(&AutomationId::new("on"));
        m.automations
            .page
            .finish_toggle(tole_desktop_model::ToggleResult::Unreachable);
        assert!(m.automations.page.notice.is_some());
        m.automations_dismiss();
        assert!(m.automations.page.notice.is_none());
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::DismissNotice)
        );
    }

    #[test]
    fn opening_in_approvals_goes_to_that_page_and_names_the_request() {
        let mut m = shell();
        m.dispatch(Action::SelectSection(Section::Automations));
        m.automations_open_approval("apr-1");
        assert_eq!(m.state.section, Section::Approvals);
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::OpenInApprovals("apr-1".to_owned()))
        );
    }

    #[test]
    fn two_presses_before_the_host_looks_are_two_calls_oldest_first() {
        let mut m = shell();
        m.automations_switch(&AutomationId::new("on"));
        m.automations_select(&AutomationId::new("off"));
        m.automations_dismiss();
        assert_eq!(m.pending_automations_calls(), 3);
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::SetEnabled {
                id: AutomationId::new("on"),
                enabled: false
            }),
            "the switch is not replaced by the pick"
        );
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::Select(AutomationId::new("off")))
        );
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::DismissNotice)
        );
        assert_eq!(m.take_automations_call(), None);
    }

    #[test]
    fn the_queue_is_bounded_and_drops_the_oldest_press() {
        let mut m = shell();
        for _ in 0..MAX_PENDING_CALLS + 5 {
            m.automations_dismiss();
        }
        m.automations_select(&AutomationId::new("on"));
        assert_eq!(m.pending_automations_calls(), MAX_PENDING_CALLS);
        let mut last = None;
        while let Some(call) = m.take_automations_call() {
            last = Some(call);
        }
        assert_eq!(
            last,
            Some(AutomationsCall::Select(AutomationId::new("on"))),
            "the latest press is kept"
        );
    }

    #[test]
    fn a_resume_the_model_blocks_puts_its_notice_on_the_page_and_is_still_recorded() {
        let mut m = ShellModel::default();
        let mut view = AutomationsView::default();
        let mut by_tole = job("tole", "paused");
        by_tole.created_by = "agent".into();
        by_tole.awaiting_review = true;
        view.page
            .loaded(vec![by_tole, job("off", "paused")], Scheduler::NotRunning);
        m.set_automations(view);
        m.automations_switch(&AutomationId::new("tole"));
        assert_eq!(
            m.automations.page.notice,
            Some(Notice::NeedsOwnerReview {
                name: "job tole".into()
            })
        );
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::SetEnabled {
                id: AutomationId::new("tole"),
                enabled: true
            }),
            "the host's own page applies the same rule and says it too"
        );
        // A plan-mode server blocks every resume.
        m.automations.page.dismiss_notice();
        m.automations.page.resume_blocked = true;
        m.automations_switch(&AutomationId::new("off"));
        assert_eq!(m.automations.page.notice, Some(Notice::ServerPlanMode));
        assert_eq!(m.pending_automations_calls(), 1);
    }

    #[test]
    fn a_pause_is_never_blocked_and_a_waiting_page_asks_for_nothing() {
        let mut m = shell();
        m.automations.page.resume_blocked = true;
        m.automations_switch(&AutomationId::new("on"));
        assert_eq!(m.automations.page.notice, None);
        assert_eq!(m.pending_automations_calls(), 1);
        // The model's own pending request (`request_toggle`) also holds the
        // next press back, not only the host's `toggling`.
        let _ = m.automations.page.request_toggle(&AutomationId::new("on"));
        m.automations_switch(&AutomationId::new("off"));
        assert_eq!(m.pending_automations_calls(), 1);
    }

    #[test]
    fn picking_the_open_row_again_asks_for_a_read_and_keeps_its_history() {
        let mut m = shell();
        m.automations_select(&AutomationId::new("on"));
        let _ = m.take_automations_call();
        m.automations.history.load = Load::Ready;
        m.automations_select(&AutomationId::new("on"));
        assert_eq!(m.automations.history.load, Load::Ready, "nothing is wiped");
        assert_eq!(
            m.take_automations_call(),
            Some(AutomationsCall::Select(AutomationId::new("on")))
        );
    }
}
