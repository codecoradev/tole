//! What the driver knows, as plain data: the list, the helpers, the discussion
//! that is open, and the outcome of the owner's last estimate, start and
//! action. The driver changes it only through these methods, and the page
//! copies it whole on every change.

use super::flow::{ActionKind, ActionSlot, CallResult, EstimateSlot, RawStarted, StartSlot};
use super::form::StartRequest;
use super::helpers::HelpersState;
use super::id::DiscussionId;
use super::list::ListState;
use super::report::{RawDiscussion, Report};
use crate::plain::{printable, Load};

/// The discussion open on the page, as far as it was read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReportSlot {
    pub id: Option<DiscussionId>,
    pub load: Load,
    /// The last read of `id`. After a failed read it stays, marked by `load`.
    pub report: Option<Report>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiscussionsView {
    pub list: ListState,
    pub helpers: HelpersState,
    pub report: ReportSlot,
    pub estimate: EstimateSlot,
    pub start: StartSlot,
    pub action: ActionSlot,
    /// How many answers to a start and to a stop or resume were put in
    /// `start` and `action`: a new one is told from the one that stood there
    /// before even when the two read alike.
    pub answers: (u32, u32),
}

impl DiscussionsView {
    /// The answer to a start went into the slot.
    pub fn start_answered(&mut self, request: StartRequest, result: CallResult<RawStarted>) {
        self.start = StartSlot::answered(request, result);
        self.answers.0 = self.answers.0.wrapping_add(1);
    }

    /// The answer to a stop or a resume went into the slot.
    pub fn action_answered(&mut self, kind: ActionKind, id: DiscussionId, result: CallResult<()>) {
        self.action = ActionSlot::answered(kind, id, result);
        self.answers.1 = self.answers.1.wrapping_add(1);
    }

    /// A discussion was picked: nothing of the one before is shown for it.
    pub fn select(&mut self, id: Option<DiscussionId>) {
        let load = if id.is_some() {
            Load::Loading
        } else {
            Load::Idle
        };
        self.report = ReportSlot {
            id,
            load,
            report: None,
        };
    }

    /// A read of the open discussion. An answer for another one (the owner
    /// picked again meanwhile) is not shown, but its read still tells the
    /// list whether that discussion runs, which the list's row did not say.
    /// Returns whether the answer is the open discussion's usable report:
    /// only then is the read a success; the report shown before is not.
    pub fn report_loaded(&mut self, raw: RawDiscussion) -> bool {
        let Some(report) = Report::new(raw) else {
            return false;
        };
        self.list.live_read(&report.id, report.live);
        if self.report.id.as_ref() != Some(&report.id) {
            return false;
        }
        self.report.load = Load::Ready;
        self.report.report = Some(report);
        true
    }

    /// The answer to a probe of `asked`: it counts only when it names that
    /// discussion (an answer for another says nothing about this one), and
    /// then returns true.
    pub fn probe_loaded(&mut self, asked: &DiscussionId, raw: RawDiscussion) -> bool {
        let named = raw.id == asked.as_str();
        if named {
            self.report_loaded(raw);
        }
        named
    }

    pub fn report_failed(&mut self, id: &DiscussionId, message: &str) {
        if self.report.id.as_ref() == Some(id) {
            self.report.load = Load::Failed(printable(message, 200));
        }
    }

    /// The open discussion's report, only when it is the one picked.
    pub fn shown_report(&self) -> Option<&Report> {
        let report = self.report.report.as_ref()?;
        (self.report.id.as_ref() == Some(&report.id)).then_some(report)
    }
}

#[cfg(test)]
mod tests {
    use super::super::list::RawRow;
    use super::super::report::fixtures::raw;
    use super::super::standing::Liveness;
    use super::*;

    fn id(s: &str) -> DiscussionId {
        DiscussionId::new(s).unwrap()
    }

    #[test]
    fn a_read_for_another_discussion_is_dropped() {
        let mut v = DiscussionsView::default();
        v.select(Some(id("a")));
        assert_eq!(v.report.load, Load::Loading);
        v.report_loaded(raw("b"));
        assert!(v.shown_report().is_none());
        assert_eq!(v.report.load, Load::Loading);
        v.report_loaded(raw("a"));
        assert_eq!(v.shown_report().unwrap().id, id("a"));
        v.report_failed(&id("b"), "no");
        assert_eq!(
            v.report.load,
            Load::Ready,
            "a failure for another id is dropped"
        );
        v.report_failed(&id("a"), "no route");
        assert!(matches!(v.report.load, Load::Failed(_)));
        assert!(v.shown_report().is_some(), "the last read stays");
        v.select(Some(id("c")));
        assert!(v.shown_report().is_none(), "nothing of the one before");
        v.select(None);
        assert_eq!(v.report.load, Load::Idle);
    }

    #[test]
    fn reading_a_discussion_tells_the_list_whether_it_runs() {
        let mut v = DiscussionsView::default();
        v.list.loaded(vec![RawRow {
            id: "a".into(),
            status: "open".into(),
            ..RawRow::default()
        }]);
        v.select(Some(id("a")));
        let mut d = raw("a");
        d.state = "interrupted".into();
        v.report_loaded(d);
        assert_eq!(v.list.rows[0].live, Some(Liveness::Interrupted));
    }

    #[test]
    fn a_read_of_a_discussion_that_is_not_open_still_tells_the_list() {
        let mut v = DiscussionsView::default();
        v.list.loaded(vec![RawRow {
            id: "a".into(),
            status: "open".into(),
            ..RawRow::default()
        }]);
        v.select(Some(id("other")));
        let mut d = raw("a");
        d.state = "running".into();
        v.report_loaded(d);
        assert_eq!(v.list.rows[0].live, Some(Liveness::Running));
        assert!(v.shown_report().is_none(), "it is not the one picked");
    }

    #[test]
    fn only_a_usable_answer_for_the_open_discussion_is_a_success() {
        let mut v = DiscussionsView::default();
        v.select(Some(id("a")));
        assert!(v.report_loaded(raw("a")));
        // A report is already shown: an answer for another id, or one the
        // model cannot use, must not count as a read of this one.
        assert!(!v.report_loaded(raw("b")), "another id");
        assert!(!v.report_loaded(raw("not an id")), "an unusable answer");
        assert_eq!(v.shown_report().unwrap().id, id("a"), "the old one stays");
    }

    #[test]
    fn a_probe_counts_only_for_the_discussion_it_asked_about() {
        let mut v = DiscussionsView::default();
        v.list.loaded(vec![RawRow {
            id: "a".into(),
            status: "open".into(),
            ..RawRow::default()
        }]);
        assert!(!v.probe_loaded(&id("a"), raw("b")), "named another id");
        assert_eq!(v.list.rows[0].live, None);
        assert!(v.probe_loaded(&id("a"), raw("a")));
        assert_eq!(v.list.rows[0].live, Some(Liveness::Running));
    }
}
