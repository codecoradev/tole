//! Making a past task live again: what a window knows of it, and why it can
//! fail.
//!
//! A task opened from the sidebar that is not live on the serve is only a
//! history: the serve streams events and takes prompts for a live session
//! alone. The owner's press on its row asks the serve to make it live
//! (`POST /sessions {"resume": id}`), once. Until the serve has answered the
//! task reads [`Resume::Resuming`]; an answer that is not "live" is
//! [`Resume::Failed`] with a [`ResumeProblem`], and the page keeps showing the
//! history and says so. A resume that worked is [`Resume::None`] again: the
//! task is a task like any other.
//!
//! The rule for *when* to ask is [`SessionIndex::wants_resume`]
//! (`crate::SessionIndex`): the row the owner pressed is listed and is not
//! live. Nothing here makes a call.

/// Why the serve did not make a task live again, in the terms an owner can act
/// on. The serve's own text is never shown: it can name paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeProblem {
    /// The serve has no such session in its folder (404): it was removed, or it
    /// belongs to another folder.
    NotFound,
    /// Another process has the session open, or the profile it was recorded
    /// under cannot be used now (409).
    Conflict,
    /// The serve runs as many sessions as it allows (503).
    Full,
    /// The window is still waiting for answers about other tasks: this one was
    /// not asked.
    Busy,
    /// The serve did not answer, or answered about another session: whether it
    /// did anything is not known.
    Unreachable,
    /// Any other refusal.
    Refused,
}

impl ResumeProblem {
    /// What an HTTP status of the serve stands for.
    pub fn of_status(status: u16) -> ResumeProblem {
        match status {
            404 => ResumeProblem::NotFound,
            409 => ResumeProblem::Conflict,
            503 => ResumeProblem::Full,
            _ => ResumeProblem::Refused,
        }
    }
}

/// Where the making-live of one task stands, as the page shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Resume {
    /// Nothing to say: the task was live, was made so, or was never asked.
    #[default]
    None,
    /// The serve was asked and has not answered.
    Resuming,
    /// The serve could not make it live. The history is shown, nothing can be
    /// added to it from here.
    Failed(ResumeProblem),
}

impl Resume {
    pub fn is_resuming(self) -> bool {
        self == Resume::Resuming
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_a_problem_an_owner_can_act_on() {
        assert_eq!(ResumeProblem::of_status(404), ResumeProblem::NotFound);
        assert_eq!(ResumeProblem::of_status(409), ResumeProblem::Conflict);
        assert_eq!(ResumeProblem::of_status(503), ResumeProblem::Full);
        for other in [400, 403, 500, 502, 0] {
            assert_eq!(ResumeProblem::of_status(other), ResumeProblem::Refused);
        }
    }

    #[test]
    fn a_task_nobody_asked_about_says_nothing() {
        assert_eq!(Resume::default(), Resume::None);
        assert!(Resume::Resuming.is_resuming());
        assert!(!Resume::Failed(ResumeProblem::Full).is_resuming());
    }
}
