//! What a driver tells the side panel, and how the panel takes it (#1031).
//!
//! A [`PanelFeed`] is plain data a task's driver builds from what it already
//! holds: the owner's prompts and the file edits come out of the transcript
//! ([`PanelFeed::of_transcript`]), the usage from the status the driver reads
//! from the serve. The feed has no file listing because the serve has none
//! (`files` is `None`); [`TaskPanel::adopt`] reads that as "not available",
//! not as an empty folder.
//!
//! Bounds, so a long task cannot grow the panel without limit: at most
//! [`MAX_HISTORY_ROWS`] prompts (the latest) and [`MAX_CHANGE_ROWS`] changed
//! files (the latest), each cut one-sided, never rewritten; a cut list says so
//! (`Partial::Cut`), and so does a list of a task still being read
//! (`Partial::Reading`) or whose read gave up (`Partial::Stopped`: the driver
//! stopped at its page cap or a cursor that did not move, so the rows are all
//! there will be and the words say so, not "still reading"). A file edited twice is one row, with its latest
//! action. A prompt is cut to a few times the longest line the
//! panel draws before it is cleaned, so a prompt the size of a book costs
//! no more than a short one.

use crate::plain::Load;
use crate::strings::panel as words;

use super::event::ToolEffect;
use super::panel::{
    path_key, PanelChange, PanelFile, PanelHistoryEntry, PanelUsage, Partial, TabState, TaskPanel,
    MAX_HISTORY_CHARS,
};
use super::panel_files::MAX_FILE_ROWS;
use super::transcript::{Item, StepState, Transcript};

/// The most prompts the History tab keeps (the latest).
pub const MAX_HISTORY_ROWS: usize = 200;
/// The most changed files the Changes tab keeps (the latest).
pub const MAX_CHANGE_ROWS: usize = 200;

/// A prompt is read this far before it is cleaned and cut to the panel's
/// line.
const HISTORY_READ_CHARS: usize = MAX_HISTORY_CHARS * 4;

/// What a driver knows for the panel, as of one moment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PanelFeed {
    /// The owner's prompts, oldest first (the latest [`MAX_HISTORY_ROWS`]).
    pub history: Vec<PanelHistoryEntry>,
    /// Older prompts were left out.
    pub history_cut: bool,
    /// The files the session wrote, edited or deleted, the latest change
    /// first (the latest [`MAX_CHANGE_ROWS`] files).
    pub changes: Vec<PanelChange>,
    /// Older changed files were left out.
    pub changes_cut: bool,
    /// Calls that changed something and are not file edits, so are not in
    /// `changes`.
    pub changes_other: u32,
    /// The whole history of the task was read: only then are `history` and
    /// `changes` all there is.
    pub complete: bool,
    /// The read of the history gave up before the end (`complete` stays
    /// false): the rows are all there will be, which is not "still reading".
    pub gave_up: bool,
    /// The task's files, when the serve can list them. `None`: it cannot.
    pub files: Option<Vec<PanelFile>>,
    /// The session's usage, once a read of the serve's status has brought it.
    /// `None`: not read.
    pub usage: Option<PanelUsage>,
    /// The last row of the task is Tole's finished answer (not one still being
    /// written): the turn ended by answering.
    pub answered: bool,
}

/// The tools whose target is the file they change, and what the Changes tab
/// says of each. Any other call that changes something is counted, not listed:
/// a target that is a command or an address is not a file.
fn file_action(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "write_file" => words::ACTION_WRITTEN,
        "edit_file" => words::ACTION_EDITED,
        "delete_file" => words::ACTION_DELETED,
        _ => return None,
    })
}

impl PanelFeed {
    /// The prompts and the file changes of `transcript`. `complete` is
    /// `TaskState::history_complete`. Usage and files are not in a transcript:
    /// `usage` is `None` and `files` is `None`.
    pub fn of_transcript(transcript: &Transcript, complete: bool) -> PanelFeed {
        let mut prompts: Vec<PanelHistoryEntry> = Vec::new();
        // Each change with the identity of its path (see `path_key`).
        let mut edits: Vec<(String, PanelChange)> = Vec::new();
        let (mut history_cut, mut changes_cut, mut other) = (false, false, 0u32);
        for (row, item) in transcript.items.iter().enumerate() {
            match item {
                // A note to a running turn is not a prompt.
                Item::User {
                    text, steer: false, ..
                } => {
                    prompts.push(PanelHistoryEntry {
                        seq: row as u64,
                        text: text.chars().take(HISTORY_READ_CHARS).collect(),
                    });
                    // Older prompts beyond the bound are dropped as they are
                    // passed, so a long task holds at most twice the bound.
                    if prompts.len() > MAX_HISTORY_ROWS * 2 {
                        prompts.drain(..MAX_HISTORY_ROWS);
                        history_cut = true;
                    }
                }
                Item::Work(group) => {
                    for step in &group.steps {
                        if step.effect != ToolEffect::Change || step.state != StepState::Done {
                            continue;
                        }
                        match (file_action(&step.tool), step.target.as_deref()) {
                            (Some(action), Some(path)) if !path.trim().is_empty() => {
                                // The latest change to a path replaces the
                                // earlier one.
                                let key = path_key(path);
                                edits.retain(|(k, _)| *k != key);
                                edits.push((
                                    key,
                                    PanelChange {
                                        path: path.to_owned(),
                                        action: action.to_owned(),
                                    },
                                ));
                                if edits.len() > MAX_CHANGE_ROWS * 2 {
                                    edits.drain(..MAX_CHANGE_ROWS);
                                    changes_cut = true;
                                }
                            }
                            _ => other = other.saturating_add(1),
                        }
                    }
                }
                _ => {}
            }
        }
        if prompts.len() > MAX_HISTORY_ROWS {
            prompts.drain(..prompts.len() - MAX_HISTORY_ROWS);
            history_cut = true;
        }
        if edits.len() > MAX_CHANGE_ROWS {
            edits.drain(..edits.len() - MAX_CHANGE_ROWS);
            changes_cut = true;
        }
        // The latest change first.
        let edits: Vec<PanelChange> = edits.into_iter().rev().map(|(_, c)| c).collect();
        PanelFeed {
            history: prompts,
            history_cut,
            changes: edits,
            changes_cut,
            changes_other: other,
            complete,
            gave_up: false,
            files: None,
            usage: None,
            answered: matches!(
                transcript.items.last(),
                Some(Item::Answer {
                    streaming: false,
                    ..
                })
            ),
        }
    }
}

impl PanelFeed {
    /// The feed within the panel's bounds, whatever a driver gave: the latest
    /// prompts and changes and the first files, and a list that was cut here
    /// says so as one cut by the driver does. The copy costs no more than the
    /// bounds. One file more than the panel keeps is passed on, so that
    /// `files_loaded` still sees the cut and says so.
    fn bounded(&self) -> PanelFeed {
        let history_cut = self.history.len() > MAX_HISTORY_ROWS;
        let changes_cut = self.changes.len() > MAX_CHANGE_ROWS;
        PanelFeed {
            history: self.history[self.history.len().saturating_sub(MAX_HISTORY_ROWS)..].to_vec(),
            history_cut: self.history_cut || history_cut,
            changes: self.changes[..self.changes.len().min(MAX_CHANGE_ROWS)].to_vec(),
            changes_cut: self.changes_cut || changes_cut,
            changes_other: self.changes_other,
            complete: self.complete,
            gave_up: self.gave_up,
            files: self
                .files
                .as_ref()
                .map(|f| f[..f.len().min(MAX_FILE_ROWS + 1)].to_vec()),
            usage: self.usage,
            answered: self.answered,
        }
    }
}

impl TaskPanel {
    /// Take what a driver says (within the panel's bounds: see `bounded`). `loading` is "the history is still being
    /// read". The owner's choices (tab, search, sort, hidden) are kept; an
    /// identical feed changes nothing and costs a comparison.
    pub fn adopt(&mut self, feed: &PanelFeed, loading: bool) {
        let feed = &feed.bounded();
        if self
            .fed
            .as_ref()
            .is_some_and(|(f, l)| f == feed && *l == loading)
        {
            return;
        }
        self.fed = Some((feed.clone(), loading));
        self.answered = feed.answered;
        self.adopt_derived(feed, loading);
        match &feed.files {
            Some(files) => self.files_loaded(files.clone()),
            None => self.files_from_history(),
        }
        match feed.usage {
            Some(usage) => self.usage_loaded(usage),
            None => self.usage_forget(),
        }
    }

    /// History and Changes: both come from the transcript, so both share how
    /// far it was read.
    fn adopt_derived(&mut self, feed: &PanelFeed, loading: bool) {
        let stopped = !feed.complete && feed.gave_up;
        let reading = !feed.complete && !stopped;
        let open = |rows: usize, cut: bool| -> (Load, Option<Partial>) {
            let partial = if reading {
                Some(Partial::Reading)
            } else if stopped {
                Some(Partial::Stopped)
            } else if cut {
                Some(Partial::Cut(rows))
            } else {
                None
            };
            let load = match (reading, loading, rows > 0) {
                (false, ..) if !stopped || rows > 0 => Load::Ready,
                // Gave up with nothing read: not "nothing here", not "reading".
                (false, ..) => Load::Failed(words::STOPPED.to_owned()),
                (true, true, false) => Load::Loading,
                (true, _, true) => Load::Ready,
                (true, false, false) => Load::Idle,
            };
            (load, partial)
        };
        let (load, partial) = open(feed.history.len(), feed.history_cut);
        self.history_loaded(feed.history.clone());
        set_state(&mut self.history, load, partial);
        let (load, partial) = open(feed.changes.len(), feed.changes_cut);
        self.changes_loaded(feed.changes.clone());
        self.changes_other = feed.changes_other;
        set_state(&mut self.changes, load, partial);
    }

    /// The Files tab when the serve cannot list the folder: the files the
    /// history says Tole saved or edited, the latest first, and none it deleted
    /// (those are gone; the Changes tab lists them). It reads as far as the
    /// Changes tab does: still being read, given up on, or cut.
    fn files_from_history(&mut self) {
        let rows: Vec<PanelFile> = self
            .changes_rows
            .iter()
            .filter(|c| c.action != words::ACTION_DELETED)
            .map(|c| PanelFile {
                path: c.path.clone(),
                bytes: None,
                time_ms: None,
                action: Some(c.action.clone()),
            })
            .collect();
        self.files_loaded(rows);
        self.files_derived = true;
        let (load, partial) = (self.changes.load.clone(), self.changes.partial);
        set_state(&mut self.files, load, partial);
        self.rebuild_files_rows();
    }

    /// The usage was never read (or a new driver has not read it yet).
    fn usage_forget(&mut self) {
        self.usage_rows = None;
        self.usage.load = Load::Idle;
        self.usage.unavailable = false;
    }
}

/// A tab's load and partial note after its rows were put in: the note and the
/// load of a list still being read replace the "ready" the loader set.
fn set_state(tab: &mut TabState, load: Load, partial: Option<Partial>) {
    tab.load = load;
    tab.partial = partial;
}
