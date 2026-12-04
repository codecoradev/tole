//! What a window reads to draw the Automations page: the page state and what
//! its host adds to it, as one plain value.
//!
//! The model's own mirror of the driver's view (`tole-desktop`'s
//! `AutomationsView`, which a Rune window cannot depend on): the same fields,
//! the same defaults and the same two rules, so a window that draws this value
//! says what the GPUI window says for the same state. A host fills it from its
//! driver; nothing here talks to a serve.

use super::job::AutomationId;
use super::page::{page_stops, PageStop, Standing};
use super::state::AutomationsState;
use super::toggle::ToggleDecision;
use crate::plain::Load;
use crate::skills::Badge;

/// What the host knows about the history of the selected automation, beside
/// [`AutomationsState::history`] (the page state has no place for it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryStanding {
    /// `Idle` while nothing is selected, `Loading` until the first answer for
    /// the selection, `Ready`, or `Failed` (the entries, if any, are then the
    /// last ones read and are not current).
    pub load: Load,
    /// At least this many older runs exist that were not kept.
    pub more_at_least: usize,
    /// Whether the link of every run that stopped to ask could be looked up.
    /// When false a run with no link is "not known", not "nothing waits".
    pub links_known: bool,
}

impl Default for HistoryStanding {
    fn default() -> Self {
        HistoryStanding {
            load: Load::Idle,
            more_at_least: 0,
            links_known: true,
        }
    }
}

/// The Automations page as a window draws it. [`AutomationsView::default`] is
/// the state before the first answer: no rows, not loaded, no count.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AutomationsView {
    /// The rows, the scheduler line, the selection and its history entries,
    /// the notice under the table (a refused switch) and whether a plan-mode
    /// server refuses every resume.
    pub page: AutomationsState,
    /// Jobs of the answer that are not among `page.rows` (past the cap, or an
    /// id an earlier row has). Above zero the table is not all of them.
    pub left_out: usize,
    /// The history of `page.selected`.
    pub history: HistoryStanding,
    /// The automation whose switch waits for the serve's answer: draw it busy.
    /// The switch itself still shows the state the serve last reported.
    pub toggling: Option<AutomationId>,
}

impl AutomationsView {
    /// What the page knows about its list, for the words it says
    /// ([`Standing`]).
    pub fn standing(&self) -> Standing {
        Standing {
            load: self.page.load.clone(),
            left_out: self.left_out,
            counts: self.page.counts(),
            history: self.history.load.clone(),
            history_more_at_least: self.history.more_at_least,
            links_known: self.history.links_known,
        }
    }

    /// (on, paused), only when the rows are a list that was read and is all of
    /// the jobs: `None` before the first answer, while the list is out of date
    /// or failed, and when jobs were left out.
    pub fn counts(&self) -> Option<(usize, usize)> {
        self.standing().known().then(|| self.page.counts())
    }

    /// The count the rail shows beside "Automations": the number that are on
    /// when [`counts`](Self::counts) is known, the unknown mark otherwise,
    /// never a zero made of a list nobody read.
    pub fn badge(&self) -> Badge {
        match self.counts() {
            Some((on, _paused)) => Badge::Count(on),
            None => Badge::Unknown,
        }
    }

    /// The owner picked the row `id`. `false` for a row that is not in the
    /// list, which changes nothing. Otherwise the host reads the history and
    /// feeds it back:
    ///
    /// - another row becomes the selection and its history starts reading (the
    ///   entries of an earlier selection are gone, and the page does not say
    ///   "nothing has run" about a history nobody read);
    /// - the row that is already open is a request to read it again: what is
    ///   shown (the entries, the load state, the counts) stays until the new
    ///   answer, as the driver's `select` has it.
    pub fn select(&mut self, id: &AutomationId) -> bool {
        if self.page.row(id).is_none() {
            return false;
        }
        if self.page.selected.as_ref() == Some(id) {
            return true;
        }
        if !self.page.select(id) {
            return false;
        }
        self.history = HistoryStanding {
            load: Load::Loading,
            ..HistoryStanding::default()
        };
        true
    }

    /// What using the switch of `id` comes to, as the page's own rule
    /// ([`AutomationsState::toggle_decision`]) with the one thing only the host
    /// knows: a switch whose call is out ([`toggling`](Self::toggling)) waits
    /// for its answer, and no other is used meanwhile.
    pub fn toggle_decision(&self, id: &AutomationId) -> ToggleDecision {
        if self.toggling.is_some() {
            return ToggleDecision::Ignored;
        }
        self.page.toggle_decision(id)
    }

    /// The controls Tab visits on the page, first to last
    /// ([`page_stops`] over what is drawn).
    pub fn stops(&self) -> Vec<PageStop> {
        page_stops(
            &self.page.rows,
            self.page.notice.is_some(),
            &self.page.history,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::job::raw_job;
    use super::super::state::Scheduler;
    use super::super::toggle::ToggleResult;
    use super::*;

    fn read() -> AutomationsView {
        let mut view = AutomationsView::default();
        view.page.loaded(
            vec![
                raw_job("a", "cli", "active", false),
                raw_job("b", "cli", "paused", false),
            ],
            Scheduler::new(true, Some("serve")),
        );
        view
    }

    #[test]
    fn nothing_is_known_before_the_first_answer() {
        let view = AutomationsView::default();
        assert_eq!(view.counts(), None);
        assert_eq!(view.badge(), Badge::Unknown);
        assert!(view.stops().is_empty());
        assert_eq!(view.history, HistoryStanding::default());
        assert!(view.history.links_known, "links are assumed known");
    }

    #[test]
    fn a_count_is_given_only_for_a_list_that_was_read_and_is_all_of_the_jobs() {
        let mut view = read();
        assert_eq!(view.counts(), Some((1, 1)));
        assert_eq!(view.badge(), Badge::Count(1));
        view.left_out = 2;
        assert_eq!((view.counts(), view.badge()), (None, Badge::Unknown));
        view.left_out = 0;
        view.page.load_failed("down");
        assert_eq!((view.counts(), view.badge()), (None, Badge::Unknown));
    }

    #[test]
    fn an_empty_list_that_was_read_is_a_count_of_zero_and_not_the_unknown_mark() {
        let mut view = AutomationsView::default();
        view.page.loaded(Vec::new(), Scheduler::NotRunning);
        assert_eq!(view.counts(), Some((0, 0)));
        assert_eq!(view.badge(), Badge::Count(0));
    }

    #[test]
    fn the_standing_carries_the_history_fields_of_the_host() {
        let mut view = read();
        view.history = HistoryStanding {
            load: Load::Failed("down".into()),
            more_at_least: 4,
            links_known: false,
        };
        let st = view.standing();
        assert_eq!(st.history, Load::Failed("down".into()));
        assert_eq!((st.history_more_at_least, st.links_known), (4, false));
        assert_eq!(st.counts, (1, 1));
        assert!(st.known());
    }

    #[test]
    fn picking_a_row_starts_its_history_over_and_a_missing_row_changes_nothing() {
        let mut view = read();
        view.history = HistoryStanding {
            load: Load::Ready,
            more_at_least: 3,
            links_known: false,
        };
        assert!(!view.select(&AutomationId::new("missing")));
        assert_eq!(view.history.load, Load::Ready, "nothing changed");
        assert!(view.select(&AutomationId::new("b")));
        assert_eq!(view.page.selected, Some(AutomationId::new("b")));
        assert_eq!(
            view.history,
            HistoryStanding {
                load: Load::Loading,
                more_at_least: 0,
                links_known: true
            }
        );
        assert!(view.page.history.is_empty());
    }

    #[test]
    fn picking_the_open_row_again_is_a_fresh_read_that_keeps_what_is_shown() {
        use super::super::run::RawRun;
        let mut view = read();
        assert!(view.select(&AutomationId::new("a")));
        view.page.history_loaded(
            &AutomationId::new("a"),
            vec![RawRun {
                fire_id: "f".into(),
                scheduled_for: 1,
                status: Some("ok".into()),
                session_id: None,
                approval_id: None,
                output: String::new(),
                output_truncated: false,
            }],
        );
        view.history = HistoryStanding {
            load: Load::Ready,
            more_at_least: 3,
            links_known: false,
        };
        let before = view.clone();
        assert!(
            view.select(&AutomationId::new("a")),
            "the host is asked to read it again"
        );
        assert_eq!(view, before, "the entries and the load state stay");
        assert_eq!(view.page.history.len(), 1);
    }

    #[test]
    fn the_decision_waits_while_a_switch_call_is_out_and_otherwise_is_the_pages() {
        use super::super::toggle::ToggleIntent;
        let mut view = read();
        assert_eq!(
            view.toggle_decision(&AutomationId::new("b")),
            ToggleDecision::Send(ToggleIntent::Resume)
        );
        view.toggling = Some(AutomationId::new("a"));
        assert_eq!(
            view.toggle_decision(&AutomationId::new("b")),
            ToggleDecision::Ignored
        );
    }

    #[test]
    fn the_stops_are_the_pages_over_the_rows_the_notice_and_the_history() {
        let mut view = read();
        assert_eq!(view.stops().len(), 4, "a row and a switch for each job");
        let _ = view.page.request_toggle(&AutomationId::new("a"));
        view.page.finish_toggle(ToggleResult::Unreachable);
        assert!(view.page.notice.is_some());
        assert_eq!(view.stops().last(), Some(&PageStop::DismissNotice));
    }
}
