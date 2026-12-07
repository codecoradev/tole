//! "Care" (board S3: "Care: ask me first"): how careful a task is, as the
//! composer says it.
//!
//! A serve moves an open task up one order and nowhere else (`POST
//! /sessions/{id}/care`, #1378): `Configured` < `AskFirst` < `LookOnly`. A task
//! can be made stricter than it is, never looser; to allow more the owner
//! edits the config in a terminal, and nothing here can do that. Reads never
//! ask, so there is no level "ask me about reads", and "just do it" cannot go
//! beyond what the owner's config allows: that level is `Configured`, and a
//! delete still asks there. `LookOnly` (plan mode) is chosen when the task is
//! made; no choice leads to it. [`TaskCare::choices`] lists only the levels
//! stricter than the current one, so the window cannot offer a looser one.

/// How careful a task is, from the loosest level to the strictest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskCare {
    /// What the owner's config and profile give the task (the allow list applies).
    Configured,
    /// Tole asks the owner before it changes anything, allow list or not.
    AskFirst,
    /// Plan mode: no tool that changes anything is registered.
    LookOnly,
}

impl TaskCare {
    /// The care of a task opened in plan mode or not (`StatusRow::look_only`),
    /// for a serve that does not say its care.
    pub fn of(look_only: bool) -> TaskCare {
        if look_only {
            TaskCare::LookOnly
        } else {
            TaskCare::AskFirst
        }
    }

    /// The word of the wire (`care` of the status and of the care request).
    pub fn wire(self) -> &'static str {
        match self {
            TaskCare::Configured => "configured",
            TaskCare::AskFirst => "ask_first",
            TaskCare::LookOnly => "look_only",
        }
    }

    /// The level a wire word names; `None` for any other word.
    pub fn from_wire(word: &str) -> Option<TaskCare> {
        [TaskCare::Configured, TaskCare::AskFirst, TaskCare::LookOnly]
            .into_iter()
            .find(|c| c.wire() == word)
    }

    /// What the owner can ask for from here: the levels the window can reach
    /// that are stricter than this one. `LookOnly` is never one of them.
    pub fn choices(self) -> &'static [TaskCare] {
        match self {
            TaskCare::Configured => &[TaskCare::AskFirst],
            TaskCare::AskFirst | TaskCare::LookOnly => &[],
        }
    }

    /// Whether the owner can change it for an open task.
    pub fn changeable(self) -> bool {
        !self.choices().is_empty()
    }

    /// Whether a request for `to` can be sent: it is one of the choices.
    pub fn can_request(self, to: TaskCare) -> bool {
        self.choices().contains(&to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strings::task as words;

    const ALL: [TaskCare; 3] = [TaskCare::Configured, TaskCare::AskFirst, TaskCare::LookOnly];

    #[test]
    fn care_of_a_task_without_a_stated_level_follows_how_it_was_started() {
        assert_eq!(TaskCare::of(false), TaskCare::AskFirst);
        assert_eq!(TaskCare::of(true), TaskCare::LookOnly);
    }

    #[test]
    fn no_choice_is_looser_than_the_current_level_and_look_only_is_unreachable() {
        for from in ALL {
            for to in ALL {
                if from.can_request(to) {
                    assert!(to > from, "{from:?} -> {to:?} would loosen");
                    assert_ne!(to, TaskCare::LookOnly);
                }
            }
            assert_eq!(from.changeable(), !from.choices().is_empty());
        }
        assert!(TaskCare::Configured.changeable());
        assert!(!TaskCare::AskFirst.changeable() && !TaskCare::LookOnly.changeable());
    }

    #[test]
    fn the_wire_words_round_trip_and_an_unknown_word_is_none() {
        for c in ALL {
            assert_eq!(TaskCare::from_wire(c.wire()), Some(c));
        }
        for bad in ["", "Configured", "ask first", "allow_all", "look_only "] {
            assert_eq!(TaskCare::from_wire(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_words_say_what_is_true() {
        let labels: Vec<_> = ALL.iter().map(|c| words::care_label(*c)).collect();
        assert_eq!(words::care_label(TaskCare::AskFirst), "Care: ask me first");
        for (i, a) in labels.iter().enumerate() {
            assert!(a.starts_with("Care: "), "{a}");
            assert!(labels.iter().skip(i + 1).all(|b| b != a), "{a}");
        }
        for care in ALL {
            assert!(!words::care_reason(care).is_empty());
        }
        assert!(words::care_reason(TaskCare::AskFirst).contains("asks"));
        assert!(words::care_reason(TaskCare::LookOnly).contains("Look only"));
        // The owner's terminal is the only way to allow more, and it is said.
        assert!(words::care_reason(TaskCare::Configured).contains("config"));
    }
}
