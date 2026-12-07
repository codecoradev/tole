//! "Care" (board S3: "Care: ask me first"): how careful a task is, as the
//! composer says it.
//!
//! A serve moves an open task up one order and nowhere else (`POST
//! /sessions/{id}/care`): `Configured` < `AskFirst` < `LookOnly`. A task
//! can be made stricter than it is, never looser; to allow more the owner
//! edits the config in a terminal, and nothing here can do that. The level the
//! window draws is the one the serve states for the task (`StatusRow::care`);
//! when it states none, or a word this window does not know, the window says it
//! does not know and guesses nothing. Reads never ask, so there is no level
//! "ask me about reads", and "just do it" cannot go beyond what the owner's
//! config allows: that level is `Configured`. `LookOnly` (plan mode) is chosen
//! when the task is made; no choice leads to it. [`TaskCare::choices`] lists
//! only the levels stricter than the current one, so the window cannot offer a
//! looser one.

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
    /// The word of the wire (`care` of the status and of the care request).
    pub fn wire(self) -> &'static str {
        match self {
            TaskCare::Configured => "configured",
            TaskCare::AskFirst => "ask_first",
            TaskCare::LookOnly => "look_only",
        }
    }

    /// The level the serve states, if it states a word this window knows.
    pub fn stated(word: Option<&str>) -> Option<TaskCare> {
        word.and_then(TaskCare::from_wire)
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
    fn the_stated_level_is_read_and_an_unknown_or_missing_word_is_not_guessed() {
        assert_eq!(
            TaskCare::stated(Some("configured")),
            Some(TaskCare::Configured)
        );
        assert_eq!(
            TaskCare::stated(Some("ask_first")),
            Some(TaskCare::AskFirst)
        );
        assert_eq!(
            TaskCare::stated(Some("look_only")),
            Some(TaskCare::LookOnly)
        );
        for word in [
            None,
            Some(""),
            Some("ASK_FIRST"),
            Some("allow_all"),
            Some("ask_first "),
        ] {
            assert_eq!(TaskCare::stated(word), None, "{word:?}");
        }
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

    /// The exact sentences are pinned: a change of a word must be a change of
    /// this test, read by someone who knows what the serve does.
    #[test]
    fn the_words_are_the_exact_sentences_each_level_makes_true() {
        let said = |c| (words::care_label(c), words::care_reason(c));
        assert_eq!(
            said(Some(TaskCare::Configured)),
            (
                "Care: as configured",
                "Tole follows your config: steps you allowed there run without asking, and any other step that changes something asks you first. You can make this task stricter; allowing more is done in your config."
            )
        );
        assert_eq!(
            said(Some(TaskCare::AskFirst)),
            (
                "Care: ask me first",
                "Tole asks you before any step of this task that changes something, even one your config allows. Helpers it starts get none of your pre-allowed steps either, only the step that reports back to this task. Reading never asks. This cannot be loosened here."
            )
        );
        assert_eq!(
            said(Some(TaskCare::LookOnly)),
            (
                "Care: look only",
                "This task was started in Look only mode: it can read, and nothing can be changed. It is fixed for the whole task."
            )
        );
        assert_eq!(
            said(None),
            (
                "Care: not known",
                "This server did not say how careful Tole is in this task, so this window cannot say either."
            )
        );
    }

    /// What the window cannot know is never promised: no delete, no "always",
    /// no claim that holds only for some sessions.
    #[test]
    fn no_sentence_promises_more_than_the_serve_does() {
        let all = [
            Some(TaskCare::Configured),
            Some(TaskCare::AskFirst),
            Some(TaskCare::LookOnly),
            None,
        ];
        for care in all {
            let text =
                format!("{} {}", words::care_label(care), words::care_reason(care)).to_lowercase();
            for banned in [
                "delete",
                "destructive",
                "always",
                "whatever",
                "everything",
                "no pre-allowed",
                "nothing at all",
            ] {
                assert!(!text.contains(banned), "{care:?} says {banned:?}: {text}");
            }
        }
        // The two levels that differ say different things.
        assert_ne!(
            words::care_reason(Some(TaskCare::Configured)),
            words::care_reason(Some(TaskCare::AskFirst))
        );
    }
}
