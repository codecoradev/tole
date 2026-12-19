//! Words of the "Done" moment of a task (board S12), of the Files tab's new
//! lines and of "Open the folder". Reached as `strings::done`.
//!
//! English only for now. Every word an owner reads here is a constant or a
//! function of this module and of no other: a view draws what the model
//! returns and holds no literal. A second language is a second module with the
//! same names and signatures (the way a locale is added to this table), and
//! the choice between them is one `use` in [`crate::strings`], not a change in
//! a rule or a view.
//!
//! Plain words, no "tool", "path" or "history". The window says what it knows
//! and no more: "your work is safe" is said only where the history proves it
//! ([`SAFE_NOTHING_CHANGED`], [`SAFE_LOOK_ONLY`]); a task that ran programs, or
//! was read in part, gets a note and no such line. A written file is "saved"
//! because the history cannot tell a new file from one that was written over.

use crate::open_folder::OpenOutcome;
use crate::task::{Counts, DoneKind};

pub use super::failure::{HIDE_DETAILS, SHOW_DETAILS};

/// The title of the moment.
pub const TITLE: &str = "All done";
/// The accessible name of the card, before its summary.
pub const REGION: &str = "Task finished";

/// The summary when nothing was changed and that is known.
pub const SUMMARY_NOTHING_CHANGED: &str = "Tole finished without changing anything.";
/// The summary of a task that was started as look only.
pub const SUMMARY_LOOK_ONLY: &str = "Tole finished. This task was look only.";
/// The summary when no change is listed and something may still have changed.
pub const SUMMARY_NOTHING_LISTED: &str = "Tole finished. No changes are listed.";
/// After the listed changes: nothing else was changed, and that is known.
pub const SUMMARY_NOTHING_ELSE: &str = "changed nothing else.";
/// After the listed changes: more may have been changed.
pub const SUMMARY_MAY_BE_MORE: &str = "It may have changed more.";

/// The line that says the work is safe. Said for these two cases only.
pub const SAFE_NOTHING_CHANGED: &str = "Your work is safe: nothing was changed.";
pub const SAFE_LOOK_ONLY: &str = "Your work is safe: Tole could not change anything in this task.";

/// Notes under the summary, for what the window cannot vouch for.
pub const NOTE_UNSETTLED: &str =
    "A step did not finish cleanly, so something else may have been changed.";
pub const NOTE_PARTLY_READ: &str =
    "Tole could not read the whole task, so this list may be incomplete.";

/// Technical details: what each row is.
pub const DETAIL_STEPS: &str = "Steps";
pub const DETAIL_NOT_SHOWN: &str = "Not shown";

/// The Files tab: what its list is, since the serve cannot list a folder.
pub const FILES_FROM_HISTORY: &str =
    "Files Tole saved or edited in this task. It is not a list of everything in the folder.";
/// The Files tab with nothing in it.
pub const FILES_EMPTY: &str = "Tole has not saved or edited a file in this task.";

/// The button that shows the task's folder in the computer's file manager.
pub const OPEN_FOLDER: &str = "Open the folder";

/// What a refused or failed open of the folder says.
pub const OPEN_NOT_FOUND: &str = "Tole could not find that folder. It may have been moved.";
pub const OPEN_REFUSED: &str = "Tole will not open this one: it is not an ordinary folder.";
pub const OPEN_FAILED: &str = "Tole could not open the folder. Open it from your file manager.";

/// The note under a button after an open that did not work; `None` for one that
/// did.
pub fn open_outcome(outcome: OpenOutcome) -> Option<&'static str> {
    match outcome {
        OpenOutcome::Opened => None,
        OpenOutcome::NotFound => Some(OPEN_NOT_FOUND),
        OpenOutcome::Refused => Some(OPEN_REFUSED),
        OpenOutcome::Failed => Some(OPEN_FAILED),
    }
}

/// The accessible name of the button for a folder called `name`.
pub fn open_folder_label(name: &str) -> String {
    format!("{OPEN_FOLDER} {name}")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "saved 2 files", "edited 1 file", "deleted 1 file".
fn part(kind: DoneKind, n: usize) -> String {
    let (verb, count) = match kind {
        DoneKind::Saved => ("saved", plural(n, "file", "files")),
        DoneKind::Edited => ("edited", plural(n, "file", "files")),
        DoneKind::Deleted => ("deleted", plural(n, "file", "files")),
    };
    format!("{verb} {count}")
}

/// "Tole saved 2 files and edited 1 file", with the clause that closes it:
/// `nothing_else` (it is known that nothing else was changed) or not. Kinds
/// with no file are left out; `counts` is in the order saved, edited, deleted.
pub fn summary(counts: [usize; 3], nothing_else: bool) -> String {
    let kinds = [DoneKind::Saved, DoneKind::Edited, DoneKind::Deleted];
    let parts: Vec<String> = kinds
        .into_iter()
        .zip(counts)
        .filter(|(_, n)| *n > 0)
        .map(|(kind, n)| part(kind, n))
        .collect();
    let joined = match parts.as_slice() {
        [] => return SUMMARY_NOTHING_LISTED.to_owned(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    };
    if nothing_else {
        let comma = if parts.len() > 1 { "," } else { "" };
        format!("Tole {joined}{comma} and {SUMMARY_NOTHING_ELSE}")
    } else {
        format!("Tole {joined}. {SUMMARY_MAY_BE_MORE}")
    }
}

/// The line under a file's name: what was done and where ("Saved in
/// Documents / Reports"). `place` is `None` for a file with no folder part.
pub fn file_line(kind: DoneKind, place: Option<&str>) -> String {
    let (verb, prep) = match kind {
        DoneKind::Saved => ("Saved", "in"),
        DoneKind::Edited => ("Edited", "in"),
        DoneKind::Deleted => ("Deleted", "from"),
    };
    match place {
        Some(place) => format!("{verb} {prep} {place}"),
        None => verb.to_owned(),
    }
}

/// The separator of a place's parts ("Documents / Reports").
pub const PLACE_SEPARATOR: &str = " / ";
/// Before a place that was cut at the front.
pub const PLACE_CUT: &str = "\u{2026}";

/// "12 steps · 38 read · 3 changed".
pub fn steps_detail(steps: usize, counts: Counts) -> String {
    format!(
        "{} · {}",
        plural(steps, "step", "steps"),
        crate::task_strings::counts_label(counts)
    )
}

/// "and 3 more. See the Changes tab." under a list of changed files cut short.
pub fn more_changes(more: usize) -> String {
    format!("and {more} more. See the Changes tab.")
}

/// The reading of the whole card for a screen reader: the title, then the
/// summary.
pub fn label(summary: &str) -> String {
    format!("{REGION}. {summary}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_each_kind_that_has_a_file_and_closes_as_asked() {
        assert_eq!(
            summary([1, 0, 0], true),
            "Tole saved 1 file and changed nothing else."
        );
        assert_eq!(
            summary([2, 1, 0], true),
            "Tole saved 2 files and edited 1 file, and changed nothing else."
        );
        assert_eq!(
            summary([2, 1, 1], false),
            "Tole saved 2 files, edited 1 file and deleted 1 file. It may have changed more."
        );
        assert_eq!(
            summary([0, 0, 3], true),
            "Tole deleted 3 files and changed nothing else."
        );
    }

    #[test]
    fn a_file_line_says_what_and_where_and_never_a_dangling_preposition() {
        assert_eq!(
            file_line(DoneKind::Saved, Some("Documents / Reports")),
            "Saved in Documents / Reports"
        );
        assert_eq!(file_line(DoneKind::Edited, None), "Edited");
        assert_eq!(
            file_line(DoneKind::Deleted, Some("Old")),
            "Deleted from Old"
        );
    }

    #[test]
    fn only_a_failed_open_has_words_and_each_has_its_own() {
        assert_eq!(open_outcome(OpenOutcome::Opened), None);
        let said: Vec<_> = [
            OpenOutcome::NotFound,
            OpenOutcome::Refused,
            OpenOutcome::Failed,
        ]
        .into_iter()
        .map(|o| open_outcome(o).expect("words"))
        .collect();
        assert!(said[0] != said[1] && said[1] != said[2] && said[0] != said[2]);
    }

    #[test]
    fn the_safe_lines_promise_only_what_they_name() {
        for line in [SAFE_NOTHING_CHANGED, SAFE_LOOK_ONLY] {
            assert!(line.starts_with("Your work is safe:") && line.ends_with('.'));
        }
        // No other line of the moment claims safety.
        for other in [
            SUMMARY_NOTHING_CHANGED,
            SUMMARY_LOOK_ONLY,
            SUMMARY_NOTHING_LISTED,
            SUMMARY_MAY_BE_MORE,
            NOTE_UNSETTLED,
            NOTE_PARTLY_READ,
            FILES_FROM_HISTORY,
        ] {
            assert!(!other.to_lowercase().contains("safe"), "{other}");
        }
    }
}
