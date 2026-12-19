//! Whether the owner can press Start now: the gate of the new-discussion form.

use super::flow::{EstimateSlot, Problem, StartSlot};
use super::form::StartRequest;
use super::page::{DiscussionsPage, StartGate};

impl DiscussionsPage {
    pub fn start_gate(&self) -> StartGate {
        let request = match self.form.request(&self.view.helpers) {
            Ok(r) => r,
            Err(problem) => return StartGate::Blocked(problem),
        };
        if self.sending.is_some() || matches!(self.view.start, StartSlot::Starting(_)) {
            return StartGate::Sending;
        }
        if self.unclear_for(&request) {
            return StartGate::Unclear;
        }
        if self.asked.as_ref().map(|(r, _)| r) == Some(&request) {
            return StartGate::Estimating;
        }
        match &self.view.estimate {
            EstimateSlot::Ready(e) if e.request == request => StartGate::Ready,
            EstimateSlot::Asking(r) if *r == request => StartGate::Estimating,
            _ => StartGate::NeedsEstimate,
        }
    }

    /// Whether the last start came back unclear for this form and the list
    /// has not been read since: a second start could be a second spend.
    fn unclear_for(&self, request: &StartRequest) -> bool {
        let StartSlot::Failed(r, Problem::Unclear) = &self.view.start else {
            return false;
        };
        let mut r = r.clone();
        r.id = None;
        // Not yet seen by `adopt` counts as locked.
        r == *request
            && !self.unclear_at.is_some_and(|(reads, at)| {
                at == self.view.answers.0 && reads != self.view.list.reads
            })
    }
}
