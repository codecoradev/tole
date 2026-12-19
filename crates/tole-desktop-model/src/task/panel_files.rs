//! The Files tab of the side panel: its rows, the search and the sort.
//!
//! The serve cannot list a task's files, so a driver gives none and the tab
//! lists the files the history says Tole saved or edited (`PanelFeed`'s
//! `files_from_history`); a listing, the day a serve gives one, uses the same
//! rows, search and sort, tested here and in `panel_tests`. A list is bounded: at most
//! [`MAX_FILE_ROWS`] files are kept, and at most [`VISIBLE_ROWS`] are drawn
//! with a line for the rest.

use std::cmp::Reverse;

use crate::plain::{printable, Load};
use crate::strings;

use super::panel::{
    PanelFile, Partial, TaskPanel, MAX_ACTION_CHARS, MAX_SEARCH_CHARS, MAX_WHY_CHARS,
};

/// The most files a read keeps (the first, in the order the source gave).
pub const MAX_FILE_ROWS: usize = 2_000;
/// The most rows of any list the panel draws; a longer list says how many more.
pub const VISIBLE_ROWS: usize = 200;

/// How the Files tab sorts its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilesSort {
    /// Newest first (by the file's time; a row with no time last; ties by
    /// path). The rows derived from the history, which gives no times, keep
    /// the order they come in: the latest change first.
    #[default]
    Newest,
    /// By path, ascending.
    Path,
}

impl FilesSort {
    pub fn label(self) -> &'static str {
        match self {
            FilesSort::Newest => strings::PANEL_SORT_NEWEST,
            FilesSort::Path => strings::PANEL_SORT_PATH,
        }
    }

    /// The next sort in the cycle (the header button walks this order).
    pub fn next(self) -> Self {
        match self {
            FilesSort::Newest => FilesSort::Path,
            FilesSort::Path => FilesSort::Newest,
        }
    }
}

impl TaskPanel {
    // ---- Files -------------------------------------------------------------

    /// The visible Files rows, after the search and the sort.
    pub fn files(&self) -> &[PanelFile] {
        &self.files_rows
    }

    /// The Files summary line: how many files the visible list holds.
    pub fn files_summary(&self) -> String {
        format!("{} {}", self.files_rows.len(), strings::PANEL_FILES_SUMMARY)
    }

    /// The Files search text as the model cleaned it; empty means no search.
    pub fn files_search(&self) -> &str {
        &self.files_search
    }

    pub fn files_sort(&self) -> FilesSort {
        self.files_sort
    }

    /// Search text applied to the Files tab. A row the search drops is not
    /// lost: the full list is kept and clearing the search brings it back.
    pub fn set_files_search(&mut self, text: &str) {
        self.files_search = printable(text, MAX_SEARCH_CHARS);
        self.rebuild_files_rows();
    }

    /// Sort applied to the Files tab (the header button walks the cycle).
    pub fn set_files_sort(&mut self, sort: FilesSort) {
        self.files_sort = sort;
        self.rebuild_files_rows();
    }

    /// The driver answers a Files read with the rows it got.
    pub fn files_loaded(&mut self, mut rows: Vec<PanelFile>) {
        for f in &mut rows {
            f.path = super::panel::path_text(&f.path);
            f.action = f.action.take().map(|a| printable(&a, MAX_ACTION_CHARS));
        }
        self.files.partial = (rows.len() > MAX_FILE_ROWS).then_some(Partial::Cut(MAX_FILE_ROWS));
        rows.truncate(MAX_FILE_ROWS);
        self.files_all = rows;
        self.files.unavailable = false;
        self.files_derived = false;
        self.files.load = Load::Ready;
        self.rebuild_files_rows();
        self.files.summary = Some(self.files_summary());
    }

    /// The Files read failed. Kept rows turn stale; a tab with no rows reads
    /// the failure itself.
    pub fn files_failed(&mut self, why: &str) {
        self.files.load = Load::Failed(printable(why, MAX_WHY_CHARS));
    }

    /// The Files read is on its way.
    pub fn files_reading(&mut self) {
        self.files.load = Load::Loading;
    }

    /// The Files rows to draw: at most [`VISIBLE_ROWS`], and how many more
    /// the list holds.
    pub fn files_shown(&self) -> (&[PanelFile], usize) {
        let rows = self.files();
        let shown = rows.len().min(VISIBLE_ROWS);
        (&rows[..shown], rows.len() - shown)
    }

    /// Rebuilds the visible Files rows from the full list: the search
    /// filters (path contains, case-insensitive) and the sort orders. The
    /// summary line follows the visible list, so a search shows how many
    /// rows match.
    pub(super) fn rebuild_files_rows(&mut self) {
        let needle = self.files_search.to_lowercase();
        let mut rows: Vec<PanelFile> = self
            .files_all
            .iter()
            .filter(|f| needle.is_empty() || f.path.to_lowercase().contains(&needle))
            .cloned()
            .collect();
        match self.files_sort {
            FilesSort::Path => rows.sort_by(|a, b| a.path.cmp(&b.path)),
            // The history gives no times, but its rows come latest first, which
            // is the order to keep. A listing with no times has no order of its
            // own: it falls to the path tie-break below.
            FilesSort::Newest if self.files_derived => {}
            FilesSort::Newest => rows
                .sort_by(|a, b| (Reverse(a.time_ms), &a.path).cmp(&(Reverse(b.time_ms), &b.path))),
        }
        self.files_rows = rows;
        if self.files.load == Load::Ready {
            self.files.summary = Some(self.files_summary());
        }
    }
}
