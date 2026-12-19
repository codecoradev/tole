//! The colour meaning of the dot before the status sentence.

use super::resume::Resume;
use super::status::{Phase, StatusRow};
use super::view::TaskView;
use crate::tokens::Tone;

/// Going on and done read as good; waiting for the owner or stopping asks for
/// attention; a lost connection is bad; a task that has ended or not begun
/// claims nothing.
pub fn phase_tone(status: &StatusRow) -> Tone {
    match status.phase {
        Phase::Working | Phase::Resuming => Tone::Good,
        Phase::Idle if status.started => Tone::Good,
        Phase::Idle | Phase::Closed => Tone::Neutral,
        Phase::WaitingApproval | Phase::Stopping => Tone::Attention,
        Phase::Offline => Tone::Bad,
    }
}

/// The dot of a task's status row: [`phase_tone`], except while the serve is
/// asked to make the task live (attention) and when it could not (bad): the
/// phase of a history that nothing is following says "Done" and must not read
/// as good.
pub fn view_tone(view: &TaskView) -> Tone {
    match view.resume {
        Resume::Resuming => Tone::Attention,
        Resume::Failed(_) => Tone::Bad,
        Resume::None => phase_tone(&view.status),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{Counts, SendMode};

    #[rustfmt::skip]
    fn row(phase: Phase, started: bool) -> StatusRow {
        let counts = Counts::default();
        StatusRow { phase, counts, steps: 0, look_only: false, care: None, started, complete: true, can_stop: false, send: SendMode::Send }
    }

    #[test]
    fn the_dot_says_whether_the_owner_is_needed_or_something_is_wrong() {
        assert_eq!(phase_tone(&row(Phase::Working, true)), Tone::Good);
        assert_eq!(phase_tone(&row(Phase::Idle, true)), Tone::Good);
        assert_eq!(phase_tone(&row(Phase::Idle, false)), Tone::Neutral);
        assert_eq!(
            phase_tone(&row(Phase::WaitingApproval, true)),
            Tone::Attention
        );
        assert_eq!(phase_tone(&row(Phase::Stopping, true)), Tone::Attention);
        assert_eq!(phase_tone(&row(Phase::Offline, true)), Tone::Bad);
        assert_eq!(phase_tone(&row(Phase::Closed, true)), Tone::Neutral);
    }

    #[test]
    fn a_history_nothing_follows_never_reads_as_good() {
        use crate::task::ResumeProblem;
        let view = TaskView::empty(false);
        assert_eq!(view_tone(&view), phase_tone(&view.status));
        assert_eq!(view_tone(&TaskView::resuming(false)), Tone::Attention);
        let failed = view.with_resume(Resume::Failed(ResumeProblem::NotFound));
        assert_eq!(view_tone(&failed), Tone::Bad);
    }
}
