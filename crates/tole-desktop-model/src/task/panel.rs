//! The right panel of the task view (#1031): four fixed tabs — Files,
//! Changes, History, Usage — with the load-state pattern of the skills
//! screen ([`crate::plain::Load`]) per tab, an explicit empty state per tab,
//! and a **stale** state: a list that may be out of date is never drawn as
//! current.
//!
//! Fixed tabs, not free panes: the free multi-pane layout of the external
//! reference (shell reference section 10) is not adopted in v1 — no layout
//! state, no resize rules, no persistence. Model-first: no toolkit, and the
//! frozen GPUI views are not touched.
//!
//! What the serve gives today, and so what a driver can fill (#1031): Changes
//! from the file edits the transcript's tool steps carry, History from the
//! session's own prompts, Usage from the session's status (`GET
//! /sessions/{id}/status`: token counters and the context window). The serve
//! has no route that lists a task's files, so the Files tab reads
//! [`PanelBody::Unavailable`] until one exists (the rows, search and sort of
//! the tab are model-complete and tested for that day). What a driver gives
//! is a [`crate::task::PanelFeed`]; [`TaskPanel::adopt`] turns it into the
//! tab states. Nothing here reads a clock.

use crate::plain::printable;
use crate::plain::Load;
use crate::strings;

/// The tabs of the panel, in order. Fixed: the panel has exactly these four.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PanelTab {
    #[default]
    Files,
    Changes,
    History,
    Usage,
}

/// All the tabs, in the order they are drawn.
pub const PANEL_TABS: [PanelTab; 4] = [
    PanelTab::Files,
    PanelTab::Changes,
    PanelTab::History,
    PanelTab::Usage,
];

impl PanelTab {
    pub fn label(self) -> &'static str {
        match self {
            PanelTab::Files => strings::PANEL_TAB_FILES,
            PanelTab::Changes => strings::PANEL_TAB_CHANGES,
            PanelTab::History => strings::PANEL_TAB_HISTORY,
            PanelTab::Usage => strings::PANEL_TAB_USAGE,
        }
    }
}

/// What a tab shows below its heading. Like the skills `Body`, with two more
/// states a panel needs: **Empty** (loaded, genuinely nothing there —
/// distinct from not-read and from failed) and **Stale** (rows exist, but the
/// last refresh failed, so they must not read as current; the view draws the
/// stale words over the kept rows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelBody {
    /// Nothing was asked yet: not a zero.
    NotRead,
    /// The first read is on its way.
    Reading,
    /// The last read failed and the tab has no rows to keep. Carries the words.
    Failed(String),
    /// Loaded, and genuinely nothing there.
    Empty,
    /// The serve has nothing to read this tab from (no route): said as it is,
    /// never drawn as an empty list or as zeros.
    Unavailable,
    /// Rows to draw.
    Rows,
}

/// One file entry of the Files tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelFile {
    /// Path relative to the session's workspace, cleaned and cut.
    pub path: String,
    /// Bytes, when the source knows.
    pub bytes: Option<u64>,
    /// Milliseconds since the Unix epoch (the file's time), when the source
    /// knows; a row with no time sorts last in the Newest order.
    pub time_ms: Option<u64>,
}

/// One entry of the Changes tab: a file the session wrote or edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelChange {
    /// Path relative to the session's workspace, cleaned and cut.
    pub path: String,
    /// What the session did to it, cleaned and cut ("created", "edited", or
    /// the tool's own words).
    pub action: String,
}

/// One entry of the History tab: a prompt the owner sent, in the order of the
/// transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelHistoryEntry {
    /// Where the prompt stands in the transcript (its row), which is the order
    /// the list keeps.
    pub seq: u64,
    /// The first words of the prompt, cleaned and cut.
    pub text: String,
}

/// The Usage tab's numbers. Counts come from the session; the context
/// fraction is the share of the model's context window the session fills, in
/// permille so no float crosses the model's `Eq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PanelUsage {
    /// Prompt tokens of the session, when the source knows.
    pub prompt_tokens: Option<u64>,
    /// Completion tokens of the session, when the source knows.
    pub completion_tokens: Option<u64>,
    /// The context-fullness fraction, permille of the window (0..=1000).
    /// `None` is unknown — the composer shows nothing, never a guess.
    pub context_permille: Option<u16>,
    /// What the provider charged for the session so far, in millionths of a
    /// dollar, when its turns report a cost; `None` is "not reported", never
    /// a free session.
    pub cost_micros: Option<u64>,
}

impl PanelUsage {
    /// The composer's context line ("Context 48% full"); `None` when the
    /// fraction is unknown.
    pub fn context_text(&self) -> Option<String> {
        let p = self.context_permille?;
        Some(format!("{}{}%", strings::PANEL_CONTEXT_PREFIX, p / 10))
    }
}

/// How the Files tab sorts its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilesSort {
    /// Newest first (by the file's time; a row with no time last; ties by
    /// path).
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

/// The state of one tab: its load and the summary line of the last ready
/// read (the words above the rows).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct TabState {
    pub(super) load: Load,
    summary: Option<String>,
    /// The serve has no route for this tab (see [`PanelBody::Unavailable`]);
    /// cleared by the first rows it is given.
    pub(super) unavailable: bool,
    /// Why the rows are not the whole story, for the line under the summary.
    pub(super) partial: Option<Partial>,
}

/// Why a tab's rows are not all there is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Partial {
    /// The task is still being read: more rows may come.
    Reading,
    /// The list was cut to this many rows.
    Cut(usize),
}

/// The panel of one open task. `files_all` is what the last read brought
/// (the search never loses it); `files_rows` is the visible list after the
/// search and the sort.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskPanel {
    pub(super) files: TabState,
    pub(super) files_all: Vec<PanelFile>,
    files_rows: Vec<PanelFile>,
    pub(super) changes: TabState,
    pub(super) changes_rows: Vec<PanelChange>,
    /// Calls that changed something and are not file edits (a program Tole
    /// ran, a tool of a server): they are not listed, and the tab says so.
    pub(super) changes_other: u32,
    pub(super) history: TabState,
    pub(super) history_rows: Vec<PanelHistoryEntry>,
    pub(super) usage: TabState,
    pub(super) usage_rows: Option<PanelUsage>,
    /// The Files search text, cleaned and cut; empty means no search.
    files_search: String,
    /// The Files sort, applied whenever the visible list is rebuilt.
    files_sort: FilesSort,
    /// The tab the owner chose.
    selected: PanelTab,
    /// The owner hid the panel (it is open until then).
    closed: bool,
    /// The last feed [`TaskPanel::adopt`] took, to skip an identical one.
    pub(super) fed: Option<(super::PanelFeed, bool)>,
}

/// Why a tab with rows must not read as current. The words go to the view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaleWhy {
    /// The refresh failed; the words are the failure's.
    Failed(String),
}

/// Longest file path in the panel.
pub const MAX_PATH_CHARS: usize = 160;
/// Longest change action words.
pub const MAX_ACTION_CHARS: usize = 40;
/// Longest history entry text.
pub const MAX_HISTORY_CHARS: usize = 80;
/// Longest failure words.
pub const MAX_WHY_CHARS: usize = 160;
/// Longest Files search text.
pub const MAX_SEARCH_CHARS: usize = 100;

impl TaskPanel {
    /// What `tab` shows below its heading. `call_out` says a read of the
    /// tab's route is out now (the skills rule): an idle tab reads as
    /// reading, not as a blank.
    pub fn body(&self, tab: PanelTab, call_out: bool) -> PanelBody {
        if self.tab_state(tab).unavailable {
            return PanelBody::Unavailable;
        }
        let (load, has_rows) = match tab {
            PanelTab::Files => (&self.files.load, !self.files_rows.is_empty()),
            PanelTab::Changes => (&self.changes.load, !self.changes_rows.is_empty()),
            PanelTab::History => (&self.history.load, !self.history_rows.is_empty()),
            PanelTab::Usage => (&self.usage.load, self.usage_rows.is_some()),
        };
        match load {
            Load::Ready if has_rows => PanelBody::Rows,
            Load::Ready => PanelBody::Empty,
            Load::Failed(_) if has_rows => PanelBody::Rows,
            Load::Failed(why) => PanelBody::Failed(why.clone()),
            Load::Loading => PanelBody::Reading,
            Load::Idle if call_out => PanelBody::Reading,
            Load::Idle => PanelBody::NotRead,
        }
    }

    fn tab_state(&self, tab: PanelTab) -> &TabState {
        match tab {
            PanelTab::Files => &self.files,
            PanelTab::Changes => &self.changes,
            PanelTab::History => &self.history,
            PanelTab::Usage => &self.usage,
        }
    }

    /// The tab the owner chose (Files until they choose another).
    pub fn selected(&self) -> PanelTab {
        self.selected
    }

    pub fn select(&mut self, tab: PanelTab) {
        self.selected = tab;
    }

    /// The panel is shown (the owner has not hidden it).
    pub fn is_open(&self) -> bool {
        !self.closed
    }

    pub fn toggle_open(&mut self) {
        self.closed = !self.closed;
    }

    /// The serve has nothing to fill `tab` from: it reads
    /// [`PanelBody::Unavailable`] until rows are loaded into it.
    pub fn set_unavailable(&mut self, tab: PanelTab) {
        let state = match tab {
            PanelTab::Files => &mut self.files,
            PanelTab::Changes => &mut self.changes,
            PanelTab::History => &mut self.history,
            PanelTab::Usage => &mut self.usage,
        };
        state.unavailable = true;
    }

    /// Why the rows of `tab` are not all there is, when they are not.
    pub fn partial(&self, tab: PanelTab) -> Option<Partial> {
        self.tab_state(tab).partial
    }

    /// Whether the search box and the sort button are offered: only on the
    /// Files tab, and only while it holds files (a search that matches
    /// nothing keeps them, so the owner can clear it).
    pub fn files_controls(&self) -> bool {
        self.selected == PanelTab::Files && !self.files_all.is_empty()
    }

    /// How many changes are not file edits and so are not listed.
    pub fn changes_other(&self) -> u32 {
        self.changes_other
    }

    /// Whether `tab` holds rows that must not read as current, and why: the
    /// last read failed but older rows are kept.
    pub fn stale(&self, tab: PanelTab) -> Option<StaleWhy> {
        let (load, has_rows) = match tab {
            PanelTab::Files => (&self.files.load, !self.files_rows.is_empty()),
            PanelTab::Changes => (&self.changes.load, !self.changes_rows.is_empty()),
            PanelTab::History => (&self.history.load, !self.history_rows.is_empty()),
            PanelTab::Usage => (&self.usage.load, self.usage_rows.is_some()),
        };
        match (load, has_rows) {
            (Load::Failed(why), true) => Some(StaleWhy::Failed(why.clone())),
            _ => None,
        }
    }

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
            f.path = printable(&f.path, MAX_PATH_CHARS);
        }
        self.files_all = rows;
        self.files.unavailable = false;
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

    // ---- Changes -----------------------------------------------------------

    pub fn changes(&self) -> &[PanelChange] {
        &self.changes_rows
    }

    pub fn changes_summary(&self) -> String {
        format!(
            "{} {}",
            self.changes_rows.len(),
            strings::PANEL_CHANGES_SUMMARY
        )
    }

    pub fn changes_loaded(&mut self, mut rows: Vec<PanelChange>) {
        for c in &mut rows {
            c.path = printable(&c.path, MAX_PATH_CHARS);
            c.action = printable(&c.action, MAX_ACTION_CHARS);
        }
        self.changes_rows = rows;
        self.changes.unavailable = false;
        self.changes.load = Load::Ready;
        self.changes.summary = Some(self.changes_summary());
    }

    pub fn changes_failed(&mut self, why: &str) {
        self.changes.load = Load::Failed(printable(why, MAX_WHY_CHARS));
    }

    pub fn changes_reading(&mut self) {
        self.changes.load = Load::Loading;
    }

    // ---- History -----------------------------------------------------------

    /// The jump list: the owner's prompts, oldest first (a jump walks down).
    pub fn history(&self) -> &[PanelHistoryEntry] {
        &self.history_rows
    }

    /// The History summary line ("3 prompts").
    pub fn history_summary(&self) -> String {
        strings::panel::history_summary(self.history_rows.len())
    }

    pub fn history_loaded(&mut self, mut rows: Vec<PanelHistoryEntry>) {
        for h in &mut rows {
            h.text = printable(&h.text, MAX_HISTORY_CHARS);
        }
        rows.sort_by_key(|h| h.seq);
        self.history_rows = rows;
        self.history.unavailable = false;
        self.history.load = Load::Ready;
        self.history.summary = Some(String::new());
    }

    pub fn history_failed(&mut self, why: &str) {
        self.history.load = Load::Failed(printable(why, MAX_WHY_CHARS));
    }

    pub fn history_reading(&mut self) {
        self.history.load = Load::Loading;
    }

    // ---- Usage -------------------------------------------------------------

    pub fn usage(&self) -> Option<&PanelUsage> {
        self.usage_rows.as_ref()
    }

    pub fn usage_loaded(&mut self, usage: PanelUsage) {
        self.usage_rows = Some(usage);
        self.usage.unavailable = false;
        self.usage.load = Load::Ready;
        self.usage.summary = Some(String::new());
    }

    pub fn usage_failed(&mut self, why: &str) {
        self.usage.load = Load::Failed(printable(why, MAX_WHY_CHARS));
    }

    pub fn usage_reading(&mut self) {
        self.usage.load = Load::Loading;
    }

    // ---- internals ---------------------------------------------------------

    /// Rebuilds the visible Files rows from the full list: the search
    /// filters (path contains, case-insensitive) and the sort orders. The
    /// summary line follows the visible list, so a search shows how many
    /// rows match.
    fn rebuild_files_rows(&mut self) {
        let needle = self.files_search.to_lowercase();
        let mut rows: Vec<PanelFile> = self
            .files_all
            .iter()
            .filter(|f| needle.is_empty() || f.path.to_lowercase().contains(&needle))
            .cloned()
            .collect();
        match self.files_sort {
            FilesSort::Path => rows.sort_by(|a, b| a.path.cmp(&b.path)),
            FilesSort::Newest => rows
                .sort_by(|a, b| (Reverse(a.time_ms), &a.path).cmp(&(Reverse(b.time_ms), &b.path))),
        }
        self.files_rows = rows;
        if self.files.load == Load::Ready {
            self.files.summary = Some(self.files_summary());
        }
    }
}

use std::cmp::Reverse;
