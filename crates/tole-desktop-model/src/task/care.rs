//! "Care" (board S3: "Care: ask me first"): how careful a task is, as the
//! composer says it.
//!
//! The serve has no setting for it. Every tool that is not read-only asks the
//! owner first (an approval, [`crate::approvals`]), a destructive one is never
//! allowlistable, and the only other mode a task can have is plan mode, which
//! is chosen when the session is made (`POST /sessions {plan_mode}`) and shown
//! as the "Look only" chip. There is no route that changes either for a task
//! that is open. So the control is a fixed statement of what the task does,
//! not a selector, and it is never offered as one: [`TaskCare::changeable`] is
//! `false` and the window draws it disabled, with the reason in
//! `strings::task::care_reason`. When a serve gains such a route, this is the
//! place to give it choices; nothing here invents one.

/// How careful a task is, for as long as it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskCare {
    /// Tole asks the owner before it changes anything.
    AskFirst,
    /// Plan mode: no tool that changes anything is registered.
    LookOnly,
}

impl TaskCare {
    /// The care of a task opened in plan mode or not (`StatusRow::look_only`).
    pub fn of(look_only: bool) -> TaskCare {
        if look_only {
            TaskCare::LookOnly
        } else {
            TaskCare::AskFirst
        }
    }

    /// Whether the owner can change it for an open task: no (see the module).
    pub fn changeable(self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strings::task as words;

    #[test]
    fn care_follows_how_the_task_was_started_and_cannot_be_changed() {
        assert_eq!(TaskCare::of(false), TaskCare::AskFirst);
        assert_eq!(TaskCare::of(true), TaskCare::LookOnly);
        for care in [TaskCare::AskFirst, TaskCare::LookOnly] {
            assert!(!care.changeable());
        }
    }

    #[test]
    fn the_words_say_what_is_true_and_never_offer_a_choice() {
        let ask = words::care_label(TaskCare::AskFirst);
        assert_eq!(ask, "Care: ask me first");
        assert_ne!(ask, words::care_label(TaskCare::LookOnly));
        for care in [TaskCare::AskFirst, TaskCare::LookOnly] {
            let (label, why) = (words::care_label(care), words::care_reason(care));
            assert!(label.starts_with("Care: "), "{label}");
            assert!(!why.is_empty() && !label.contains('\u{25BE}'), "{label}");
        }
        // A task that asks first says it asks, whatever it was started with.
        assert!(words::care_reason(TaskCare::AskFirst).contains("asks"));
        assert!(words::care_reason(TaskCare::LookOnly).contains("Look only"));
    }
}
