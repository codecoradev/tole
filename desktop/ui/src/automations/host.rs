//! How a press on the Automations page changes the shell model.
//!
//! One method per kind of press, in the style of `ShellModel::request_start`:
//! the press is recorded for the host to take (`take_automations_call`), by id,
//! and nothing is decided here. The two changes that are the model's own and
//! need no serve are made at once: the selection (the model's
//! `AutomationsView::select`, which starts reading the history) and dismissing
//! the notice. The switch is never moved by a press: it moves when the serve
//! answers.

use tole_desktop_model::{Action, AutomationId, AutomationsView, Section, Switch};

use super::AutomationsCall;
use crate::model::ShellModel;

impl ShellModel {
    /// The page as the host's driver gives it now. The rail's count follows:
    /// the number that are on for a list that was read, the unknown mark
    /// otherwise (`AutomationsView::badge`).
    pub fn set_automations(&mut self, view: AutomationsView) {
        let badge = view.badge();
        self.automations = view;
        self.dispatch(Action::SetAutomationsOn(badge));
    }

    /// The switch of a row was used: ask for the other state than the one the
    /// serve last reported. Nothing is asked for a row that is gone, nor while
    /// another switch is waiting for its answer (one request at a time, as the
    /// page's own reducer has it).
    pub fn automations_switch(&mut self, id: &AutomationId) {
        if self.automations.toggling.is_some() {
            return;
        }
        let Some(row) = self.automations.page.row(id) else {
            return;
        };
        let enabled = row.switch != Switch::On;
        self.automations_call = Some(AutomationsCall::SetEnabled {
            id: id.clone(),
            enabled,
        });
    }

    /// A row was picked: select it (the history starts reading) and ask the
    /// host to read it.
    pub fn automations_select(&mut self, id: &AutomationId) {
        if self.automations.select(id) {
            self.automations_call = Some(AutomationsCall::Select(id.clone()));
        }
    }

    /// The notice under the table was dismissed.
    pub fn automations_dismiss(&mut self) {
        self.automations.page.dismiss_notice();
        self.automations_call = Some(AutomationsCall::DismissNotice);
    }

    /// "Open in Approvals": the shell goes to the Approvals page and the host
    /// is asked to pick the request there. A request that is no longer
    /// waiting is that page's to say.
    pub fn automations_open_approval(&mut self, approval: &str) {
        self.dispatch(Action::SelectSection(Section::Approvals));
        self.automations_call = Some(AutomationsCall::OpenInApprovals(approval.to_owned()));
    }

    /// The owner's last press on the page, once. A press the host did not take
    /// before the next one is replaced by it.
    pub fn take_automations_call(&mut self) -> Option<AutomationsCall> {
        self.automations_call.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::{Load, RawJob, Scheduler};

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
}
