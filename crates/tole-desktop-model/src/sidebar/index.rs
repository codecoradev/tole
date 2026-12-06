//! The sidebar's list as the session index gave it, and what is known of it.
//!
//! The serve lists the sessions of its workspace, past and live
//! (`GET /sessions/index`). A driver reads that list and hands the model an
//! [`IndexRead`]: the rows as mapped (names, folders, times, counts, as the
//! serve sent them) and what the read could not cover. [`SessionIndex`] decides
//! what to keep and how sure the list is, and builds the sidebar's groups from
//! it. Every rule of the list is here, none in a host:
//!
//! - **Unknown is not empty.** A list nobody has read ([`IndexLoad::Unknown`]),
//!   or that could not be read ([`IndexLoad::Unreachable`]), has no rows, and
//!   its groups are `None` (not known) unless the window itself has tasks open,
//!   which are real rows. The sidebar never draws "no tasks" for a list that was
//!   not read.
//! - **Partial is said, never hidden.** A list the serve could only give in
//!   part (more pages than were read, files it could not list, a scan that was
//!   cut) or that this side cut ([`MAX_INDEX_ROWS`], a row it refused) is
//!   [`IndexLoad::Partial`]: the rows there are real, and the groups come with
//!   [`ListNote::Partial`], so a host cannot show them without the sentence.
//! - **Open tasks alone are not a list.** With no rows from the index and a task
//!   open, the groups are the open tasks' rows only, without a header for every
//!   folder (an empty folder would read "no tasks" for a list nobody read), and
//!   come with [`ListNote::OnlyOpen`].
//! - **Nothing is made up.** A row is kept only for an id the serve can have
//!   given ([`is_session_id`]: `[A-Za-z0-9_-]`, 1 to 64 bytes, as it goes into
//!   element keys and URLs) and only once (the first, which is the newest). A
//!   name is cleaned and cut like every title ([`printable`]); a row has no
//!   preview and no reply counter, because the route carries none.
//! - **The window's own tasks are overlaid, not duplicated.** A task open in
//!   this window that the index lists keeps the index's folder and time and
//!   takes the window's fresher state (live, busy, started) and a name when
//!   the index has none; one the index does not list yet (a session made a
//!   moment ago) is a row of its own.
//!
//! Grouping, order and counts are [`group_rows`](super::group_rows)'s: newest
//! first inside a group, a folder's group always present, quick chats last.

use super::group::TaskGroup;
use super::row::RawTaskRow;
use crate::plain::printable;
use crate::task::{is_session_id, MAX_TITLE_CHARS};
use crate::ShellState;

/// The most rows of the index the model keeps (a longer list is partial).
pub const MAX_INDEX_ROWS: usize = 500;

/// The longest folder path kept (bytes). A longer one is not a path the serve
/// recorded: its row is kept, as a quick chat, and the list is partial.
pub const MAX_FOLDER_BYTES: usize = 4_096;

/// What the driver read of the index, before the model decides what it is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IndexRead {
    /// The rows in the serve's order (newest first), as the serve sent them.
    pub rows: Vec<RawTaskRow>,
    /// The serve has more pages than were read (a cursor was left, a later
    /// page failed, or the driver stopped at its own cap).
    pub more: bool,
    /// Files the serve could not list (torn, unreadable, out of the workspace).
    pub skipped: u64,
    /// The serve cut its directory scan: the oldest sessions may be missing.
    pub scan_truncated: bool,
}

/// How much of the list is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndexLoad {
    /// Nothing was read yet, or what was read is too old to trust (the machine
    /// slept, the serve was replaced). No rows.
    #[default]
    Unknown,
    /// The whole list, within [`MAX_INDEX_ROWS`].
    Ready,
    /// Some of the list: the rows are real, more may exist.
    Partial,
    /// The last read failed. The rows of an earlier one are taken back.
    Unreachable,
}

/// What the sidebar says under the list about how far it can be trusted. The
/// words are the string table's ([`strings::list_note`](crate::strings)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListNote {
    /// The index was not read: only the tasks open in this window are listed.
    OnlyOpen,
    /// The index was read in part: more sessions may exist.
    Partial,
}

/// The sidebar's groups together with what the list is worth: the groups are
/// never given without their note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexGroups {
    pub groups: Vec<TaskGroup>,
    /// `None` for a list that was read whole.
    pub note: Option<ListNote>,
}

/// The index as the model keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionIndex {
    load: IndexLoad,
    rows: Vec<RawTaskRow>,
    /// Rows this side refused or cut (a bad id, a repeat, over the cap).
    dropped: usize,
}

impl SessionIndex {
    /// Nothing is known.
    pub fn unknown() -> Self {
        SessionIndex::default()
    }

    /// The last read failed: no rows, and the list says so.
    pub fn unreachable() -> Self {
        SessionIndex {
            load: IndexLoad::Unreachable,
            ..SessionIndex::default()
        }
    }

    /// What `read` gives, after the model's rules (see the module docs).
    pub fn from_read(read: IndexRead) -> Self {
        let IndexRead {
            rows: raw,
            more,
            skipped,
            scan_truncated,
        } = read;
        let mut rows: Vec<RawTaskRow> = Vec::with_capacity(raw.len().min(MAX_INDEX_ROWS));
        let mut dropped = 0usize;
        let mut long_folder = false;
        for row in raw {
            if rows.len() >= MAX_INDEX_ROWS {
                dropped = dropped.saturating_add(1);
                continue;
            }
            if !is_session_id(&row.id) || rows.iter().any(|r| r.id == row.id) {
                dropped = dropped.saturating_add(1);
                continue;
            }
            long_folder |= row.folder.len() > MAX_FOLDER_BYTES;
            rows.push(admit(row));
        }
        let partial = more || skipped > 0 || scan_truncated || dropped > 0 || long_folder;
        SessionIndex {
            load: if partial {
                IndexLoad::Partial
            } else {
                IndexLoad::Ready
            },
            rows,
            dropped,
        }
    }

    pub fn load(&self) -> IndexLoad {
        self.load
    }

    /// The rows kept, in the serve's order.
    pub fn rows(&self) -> &[RawTaskRow] {
        &self.rows
    }

    /// How many rows this side refused or cut.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Whether the rows are a list: read, whole or in part.
    pub fn has_rows(&self) -> bool {
        matches!(self.load, IndexLoad::Ready | IndexLoad::Partial)
    }

    /// Whether a press on the row of `id` should ask the serve to make the
    /// session live first: the index lists it and says it is not live. A
    /// session the index does not list (a list nobody read, or a task made a
    /// moment ago) is never asked about: nothing says it is a past session, and
    /// a live one needs nothing. The serve answers a resume of a live session
    /// with `alreadyLive` and changes nothing, so a list that is a little old
    /// costs a call, never a second attach.
    pub fn wants_resume(&self, id: &str) -> bool {
        self.has_rows() && self.rows.iter().any(|r| r.id == id && !r.live)
    }

    /// The index's rows with the window's own tasks overlaid (see the module
    /// docs). `open` are the tasks open in this window, as rows.
    pub fn merged(&self, open: &[RawTaskRow]) -> Vec<RawTaskRow> {
        let mut rows = if self.has_rows() {
            self.rows.clone()
        } else {
            Vec::new()
        };
        for task in open.iter().filter(|t| is_session_id(&t.id)) {
            match rows.iter_mut().find(|r| r.id == task.id) {
                Some(row) => {
                    row.live = task.live;
                    row.busy = task.busy;
                    row.started |= task.started;
                    if row.name.is_none() {
                        row.name.clone_from(&task.name);
                    }
                }
                None => rows.push(task.clone()),
            }
        }
        rows
    }

    /// The sidebar's groups and what the list is worth. `open` are the
    /// window's tasks as rows and `waiting` the ids among them that wait for an
    /// OK. `None` when nothing is known: no rows from the index and no task
    /// open (never an empty list for a list that was not read). Without rows
    /// from the index the groups hold the open tasks only, none for a folder
    /// with no task, and say so ([`ListNote::OnlyOpen`]); a partial list says
    /// [`ListNote::Partial`].
    pub fn groups(
        &self,
        state: &ShellState,
        open: &[RawTaskRow],
        waiting: &[String],
    ) -> Option<IndexGroups> {
        let rows = self.merged(open);
        if !self.has_rows() {
            if rows.is_empty() {
                return None;
            }
            let mut groups = state.task_groups(&rows, waiting);
            groups.retain(|g| !g.rows.is_empty());
            return Some(IndexGroups {
                groups,
                note: Some(ListNote::OnlyOpen),
            });
        }
        Some(IndexGroups {
            groups: state.task_groups(&rows, waiting),
            note: (self.load == IndexLoad::Partial).then_some(ListNote::Partial),
        })
    }
}

/// A row the model keeps: the name cleaned and cut, an empty one none, a folder
/// too long to be a path none (so the row is a quick chat), and nothing the
/// route does not carry.
fn admit(mut row: RawTaskRow) -> RawTaskRow {
    row.name = row
        .name
        .as_deref()
        .map(|n| printable(n, MAX_TITLE_CHARS))
        .filter(|n| !n.is_empty());
    if row.folder.len() > MAX_FOLDER_BYTES {
        row.folder = String::new();
    }
    row.preview = None;
    row.new_replies = None;
    row
}
