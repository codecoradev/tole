//! What the page says: the notes under Start and beside a report, only while
//! they are still true of what is on screen, and what stands where the list,
//! the report and the cost check would be.

use super::flow::{Estimate, EstimateSlot, StartSlot};
use super::form::StartRequest;
use super::id::DiscussionId;
use super::page::{DiscussionsPage, ListBody, Note, ReportBody};
use crate::plain::Load;
use crate::skills::Badge;

impl DiscussionsPage {
    /// The notes under the Start button. A failure of the cost check or of a
    /// start belongs to the form it was made for: after an edit it is not said
    /// (the same pattern as the cost check itself). "Pressing Start again is
    /// safe" is said only while the next Start names the same discussion, that
    /// is, while the form equals the one of the attempt.
    pub fn form_notes(&self) -> Vec<String> {
        let current = self.form.request(&self.view.helpers).ok();
        let same = |r: &StartRequest| {
            current.as_ref().is_some_and(|c| {
                let mut r = r.clone();
                r.id = None;
                r == *c
            })
        };
        let estimate = match &self.view.estimate {
            EstimateSlot::Failed(r, why) if same(r) => Some(why),
            _ => None,
        };
        let start = match &self.view.start {
            StartSlot::Failed(r, why) if same(r) => Some(why),
            _ => None,
        };
        let id_kept = self.id_is_kept(current.as_ref());
        // "No answer to the cost check" is about the form it was asked for,
        // and only while nothing answered it (a late answer, or an edit,
        // takes it away).
        let lost = |n: &Note| {
            *n != Note::NoAnswerEstimate
                || (current.is_some()
                    && self.estimate_lost == current
                    && estimate.is_none()
                    && self.shown_estimate().is_none())
        };
        let note = self.form_note().filter(lost);
        crate::strings::discussions::form_notes(estimate, start, note, id_kept)
    }

    /// Say `note`, about the discussion `scope` when it is about a stop or a
    /// resume, else about the form.
    pub(super) fn say(&mut self, note: Note, scope: Option<DiscussionId>) {
        self.note = Some(note);
        self.note_for = scope;
    }

    pub(super) fn hush(&mut self) {
        self.note = None;
        self.note_for = None;
    }

    /// The note for the form: not one about a stop or a resume.
    pub(super) fn form_note(&self) -> Option<Note> {
        self.note.filter(|_| self.note_for.is_none())
    }

    /// The note for the report of `shown`: only one about that discussion's
    /// stop or resume, never a start's or another discussion's.
    pub fn report_note(&self, shown: &DiscussionId) -> Option<Note> {
        self.note.filter(|_| self.note_for.as_ref() == Some(shown))
    }

    // ---- what the page says ----

    pub fn badge(&self) -> Badge {
        self.view.list.needs_you()
    }

    pub fn list_body(&self) -> ListBody {
        if !self.view.list.rows.is_empty() {
            return ListBody::Rows;
        }
        match self.view.list.load {
            Load::Idle | Load::Loading => ListBody::Reading,
            Load::Failed(_) => ListBody::Failed,
            Load::Ready if self.view.list.left_out > 0 => ListBody::NoneShown,
            Load::Ready => ListBody::Empty,
        }
    }

    pub fn report_body(&self) -> ReportBody {
        if self.open_report().is_some() {
            return ReportBody::Show;
        }
        match self.view.report.load {
            Load::Failed(_) => ReportBody::Failed,
            _ => ReportBody::Reading,
        }
    }

    /// The cost check that belongs to the form as it is now: an answer for
    /// another request is never shown beside this one.
    pub fn shown_estimate(&self) -> Option<&Estimate> {
        let request = self.form.request(&self.view.helpers).ok()?;
        match &self.view.estimate {
            EstimateSlot::Ready(e) if e.request == request => Some(e),
            _ => None,
        }
    }

    /// Whether a cost check is there but is for an older form.
    pub fn estimate_is_stale(&self) -> bool {
        matches!(self.view.estimate, EstimateSlot::Ready(_)) && self.shown_estimate().is_none()
    }

    /// What is said about the list beside the rows: a read that failed after
    /// one that worked, and discussions it has no room for or could not name.
    pub fn list_notes(&self) -> Vec<String> {
        let list = &self.view.list;
        let mut out = Vec::new();
        if !list.rows.is_empty() && matches!(list.load, Load::Failed(_)) {
            out.push(crate::strings::discussions::LIST_OUT_OF_DATE.to_owned());
        }
        if list.left_out > 0 {
            out.push(crate::strings::discussions::not_shown(list.left_out));
        }
        if list.maybe_cut {
            out.push(crate::strings::discussions::LIST_MAY_BE_CUT.to_owned());
        }
        out
    }

    /// Whether a read of the open report failed after one that worked: what is
    /// drawn may be out of date.
    pub fn report_out_of_date(&self) -> bool {
        self.open_report().is_some() && matches!(self.view.report.load, Load::Failed(_))
    }
}
