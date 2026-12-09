//! The "Done" moment of a task (board S12): what Tole made or changed, in
//! plain words, once a task has finished.
//!
//! A pure function of what the window already holds: the status row, the
//! side panel's cleaned changes and how far they were read. It asks the serve
//! for nothing and adds no route. [`TaskDone::of`] is `None` until the task has
//! ended by answering and its history has been read ([`TaskPanel::answered`]):
//! a task that is working, waiting for an OK, stopped or being opened again has
//! no such moment.
//!
//! It says only what is known:
//!
//! - [`Assurance::NothingChanged`] and [`Assurance::LookOnly`] are the only two
//!   that carry a line saying the work is safe, and only when the whole history
//!   was read, no step is unsettled and no program or tool ran. A list of
//!   saved or edited files proves what was written, not that nothing was lost,
//!   so it never says "safe".
//! - [`Assurance::ListComplete`]: the listed files are all there is
//!   ("changed nothing else").
//! - [`Assurance::Unsure`]: something may have changed that the list does not
//!   hold (a program or a tool ran, a step did not settle, or the history was
//!   read in part); each reason is a note.
//!
//! The technical details (the steps, each file's full path) sit behind "Show
//! technical details", as everywhere else; the card itself carries names and
//! folders. A written file is "saved": the history cannot tell a new file from
//! one written over.

use crate::plain::printable;
use crate::strings::done as words;
use crate::strings::panel as panel_words;
use crate::tokens::Tone;

use super::panel::{PanelChange, PanelTab, Partial, TaskPanel};
use super::status::Phase;
use super::view::TaskView;
use super::TaskCare;

/// The most files the card lists; the rest are counted.
pub const MAX_DONE_FILES: usize = 5;
/// The most file paths the technical details list.
pub const MAX_DONE_PATHS: usize = 20;
/// The most parts of a folder's path a file's line shows (the last ones).
pub const MAX_PLACE_PARTS: usize = 3;
/// The longest file name or folder line the card shows, in characters.
pub const MAX_DONE_NAME_CHARS: usize = 80;

/// What was done to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoneKind {
    Saved,
    Edited,
    Deleted,
}

impl DoneKind {
    /// What the Changes tab's action says, as the feed writes it; `None` for
    /// words of a tool the window has no kind for.
    fn of_action(action: &str) -> Option<DoneKind> {
        match action {
            a if a == panel_words::ACTION_WRITTEN => Some(DoneKind::Saved),
            a if a == panel_words::ACTION_EDITED => Some(DoneKind::Edited),
            a if a == panel_words::ACTION_DELETED => Some(DoneKind::Deleted),
            _ => None,
        }
    }
}

/// What the window can vouch for about a finished task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assurance {
    /// The whole history was read and nothing was changed.
    NothingChanged,
    /// Nothing was changed, and the task was started as look only.
    LookOnly,
    /// The listed files are all that was changed.
    ListComplete,
    /// More may have been changed than the list says.
    Unsure,
}

/// One file the card lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoneFile {
    /// The file's own name, cleaned and cut.
    pub name: String,
    /// The folder part of its path, as "Documents / Reports" (the last parts);
    /// `None` for a file with no folder part.
    pub place: Option<String>,
    pub kind: DoneKind,
}

impl DoneFile {
    /// The line under the name: what was done and where.
    pub fn line(&self) -> String {
        words::file_line(self.kind, self.place.as_deref())
    }

    /// The row read as one phrase.
    pub fn label(&self) -> String {
        format!("{}, {}", self.name, self.line())
    }
}

/// One row of the technical details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoneDetail {
    pub label: &'static str,
    pub value: String,
}

/// The Done moment of one task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDone {
    pub assurance: Assurance,
    /// "Tole saved 1 file and changed nothing else."
    pub summary: String,
    /// The line that says the work is safe: only where it is known.
    pub safe: Option<&'static str>,
    /// What the window cannot vouch for, one line each.
    pub notes: Vec<String>,
    /// The files to list (at most [`MAX_DONE_FILES`]), the latest first.
    pub files: Vec<DoneFile>,
    /// How many more files there are than `files`.
    pub more: usize,
    /// Behind "Show technical details".
    pub details: Vec<DoneDetail>,
}

impl TaskDone {
    /// The moment of `view`, whose panel is `panel`; `None` while it is not
    /// over: the task works, waits, stops or is opened again, did not end by
    /// answering, or its history is still being read.
    pub fn of(view: &TaskView, panel: &TaskPanel) -> Option<TaskDone> {
        let status = &view.status;
        if status.phase != Phase::Idle
            || !status.started
            || view.resume.is_resuming()
            || !panel.answered()
        {
            return None;
        }
        let partial = panel.partial(PanelTab::Changes);
        if partial == Some(Partial::Reading) {
            return None;
        }
        let in_part = matches!(partial, Some(Partial::Stopped | Partial::Cut(_)));
        let other = panel.changes_other();
        let unsettled = status.counts.unsure > 0;
        let changes = panel.changes();
        let look_only = status.look_only || status.care == Some(TaskCare::LookOnly);

        let mut counts = [0usize; 3];
        for c in changes {
            if let Some(kind) = DoneKind::of_action(&c.action) {
                counts[kind as usize] += 1;
            }
        }
        let listed: usize = counts.iter().sum();
        let may_be_more = other > 0 || unsettled || in_part;
        let nothing = changes.is_empty() && status.counts.changed == 0 && !may_be_more;
        let (assurance, summary, safe) = if nothing && look_only {
            (
                Assurance::LookOnly,
                words::SUMMARY_LOOK_ONLY.to_owned(),
                Some(words::SAFE_LOOK_ONLY),
            )
        } else if nothing {
            (
                Assurance::NothingChanged,
                words::SUMMARY_NOTHING_CHANGED.to_owned(),
                Some(words::SAFE_NOTHING_CHANGED),
            )
        } else if may_be_more || listed == 0 {
            (Assurance::Unsure, words::summary(counts, false), None)
        } else {
            (Assurance::ListComplete, words::summary(counts, true), None)
        };
        let mut notes = Vec::new();
        if other > 0 {
            notes.push(panel_words::changes_other_text(other));
        }
        if unsettled {
            notes.push(words::NOTE_UNSETTLED.to_owned());
        }
        if in_part {
            notes.push(words::NOTE_PARTLY_READ.to_owned());
        }
        Some(TaskDone {
            assurance,
            summary,
            safe,
            notes,
            files: changes.iter().take(MAX_DONE_FILES).map(done_file).collect(),
            more: changes.len().saturating_sub(MAX_DONE_FILES),
            details: details(view, changes),
        })
    }

    /// The tone of the card: good where the window can vouch for the work,
    /// attention where it cannot.
    pub fn tone(&self) -> Tone {
        match self.assurance {
            Assurance::Unsure => Tone::Attention,
            _ => Tone::Good,
        }
    }

    /// The card read as one phrase.
    pub fn label(&self) -> String {
        words::label(&self.summary)
    }

    /// Whether anything is behind "Show technical details".
    pub fn has_details(&self) -> bool {
        !self.details.is_empty()
    }
}

/// The folder-and-name view of a change.
fn done_file(change: &PanelChange) -> DoneFile {
    let (name, place) = split_path(&change.path);
    DoneFile {
        name,
        place,
        kind: DoneKind::of_action(&change.action).unwrap_or(DoneKind::Edited),
    }
}

/// A path as a file name and the last parts of the folder it is in. Either
/// kind of separator splits; empty parts and "." are dropped. The text was
/// cleaned when the panel took it and is cut here.
fn split_path(path: &str) -> (String, Option<String>) {
    let mut parts: Vec<&str> = path
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    let name = parts.pop().unwrap_or(path);
    let name = printable(name, MAX_DONE_NAME_CHARS);
    if parts.is_empty() {
        return (name, None);
    }
    let cut = parts.len() > MAX_PLACE_PARTS;
    let kept = &parts[parts.len().saturating_sub(MAX_PLACE_PARTS)..];
    let mut place = kept.join(words::PLACE_SEPARATOR);
    if cut {
        place = format!("{}{}{place}", words::PLACE_CUT, words::PLACE_SEPARATOR);
    }
    (name, Some(printable(&place, MAX_DONE_NAME_CHARS)))
}

fn details(view: &TaskView, changes: &[PanelChange]) -> Vec<DoneDetail> {
    let status = &view.status;
    let mut rows = vec![DoneDetail {
        label: words::DETAIL_STEPS,
        value: words::steps_detail(status.steps, status.counts),
    }];
    rows.extend(changes.iter().take(MAX_DONE_PATHS).map(|c| DoneDetail {
        label: label_of(&c.action),
        value: c.path.clone(),
    }));
    if changes.len() > MAX_DONE_PATHS {
        rows.push(DoneDetail {
            label: words::DETAIL_NOT_SHOWN,
            value: words::more_changes(changes.len() - MAX_DONE_PATHS),
        });
    }
    rows
}

/// The label of a detail row: the Changes tab's own word for the action.
fn label_of(action: &str) -> &'static str {
    match DoneKind::of_action(action) {
        Some(DoneKind::Saved) => panel_words::ACTION_WRITTEN,
        Some(DoneKind::Deleted) => panel_words::ACTION_DELETED,
        Some(DoneKind::Edited) | None => panel_words::ACTION_EDITED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_a_name_and_the_last_parts_of_its_folder() {
        assert_eq!(
            split_path("Documents/Reports/Weekly report.txt"),
            (
                "Weekly report.txt".to_owned(),
                Some("Documents / Reports".to_owned())
            )
        );
        assert_eq!(split_path("a.txt"), ("a.txt".to_owned(), None));
        assert_eq!(split_path("./a.txt"), ("a.txt".to_owned(), None));
        assert_eq!(
            split_path("C:\\Users\\o\\Docs\\a.txt"),
            (
                "a.txt".to_owned(),
                Some("\u{2026} / Users / o / Docs".to_owned())
            )
        );
        assert_eq!(
            split_path("/home/o/a.txt"),
            ("a.txt".to_owned(), Some("home / o".to_owned()))
        );
    }

    #[test]
    fn a_name_that_is_all_separators_is_kept_as_it_came_not_blank() {
        let (name, place) = split_path("///");
        assert_eq!((name.as_str(), place), ("///", None));
    }

    #[test]
    fn the_kind_of_an_action_is_the_changes_tabs_word_and_nothing_else() {
        assert_eq!(
            DoneKind::of_action(panel_words::ACTION_WRITTEN),
            Some(DoneKind::Saved)
        );
        assert_eq!(DoneKind::of_action("renamed"), None);
        assert_eq!(label_of("renamed"), panel_words::ACTION_EDITED);
    }
}
