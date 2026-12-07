//! What the form says about the cost check, the start and the last press, only
//! while it is still true of the form on screen.

use super::flow::{EstimateSlot, StartSlot};
use super::form::StartRequest;
use super::page::DiscussionsPage;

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
        crate::strings::discussions::form_notes(estimate, start, self.note, id_kept)
    }
}
