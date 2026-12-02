//! The sidebar filter (#1375, shell reference sections 4.2 and 4.6): the
//! active tab (All, Needs you), the search text and the optional folder and
//! status filters, with a pure reducer.

use super::group::TaskGroupKey;
use super::row::TaskRow;
use crate::plain::printable;
use crate::task::Phase;

/// Longest search text kept; more is cut.
pub const MAX_SEARCH_CHARS: usize = 100;

/// The tabs above the list ("All" and "Needs you" for the reference's
/// All / Unread).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SidebarTab {
    #[default]
    All,
    NeedsYou,
}

impl SidebarTab {
    pub const ALL: [SidebarTab; 2] = [SidebarTab::All, SidebarTab::NeedsYou];
}

/// The status filter: what a row's phase must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusFilter {
    /// `Working`, `Resuming` or `Stopping`: a turn is still going.
    Working,
    /// Exactly `WaitingApproval`.
    NeedsYou,
    /// `Idle`.
    Done,
}

impl StatusFilter {
    pub const ALL: [StatusFilter; 3] = [
        StatusFilter::Working,
        StatusFilter::NeedsYou,
        StatusFilter::Done,
    ];

    pub fn matches(self, phase: Phase) -> bool {
        match self {
            StatusFilter::Working => {
                matches!(phase, Phase::Working | Phase::Resuming | Phase::Stopping)
            }
            StatusFilter::NeedsYou => phase == Phase::WaitingApproval,
            StatusFilter::Done => phase == Phase::Idle,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterAction {
    SetTab(SidebarTab),
    /// The text as typed; it is cleaned and cut.
    SetSearch(String),
    /// `None` clears it. A quick-chats filter is `Some(TaskGroupKey::QuickChats)`.
    SetFolder(Option<TaskGroupKey>),
    SetStatus(Option<StatusFilter>),
    /// Search, folder and status back to nothing; the tab stays.
    ClearFilters,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SidebarFilter {
    pub tab: SidebarTab,
    search: String,
    pub folder: Option<TaskGroupKey>,
    pub status: Option<StatusFilter>,
}

impl SidebarFilter {
    pub fn search(&self) -> &str {
        &self.search
    }

    /// Whether the search, the folder or the status narrows the list (the tab
    /// is not counted).
    pub fn is_narrowed(&self) -> bool {
        !self.search.is_empty() || self.folder.is_some() || self.status.is_some()
    }

    /// Applies one action. Whether the filter changed.
    pub fn apply(&mut self, action: FilterAction) -> bool {
        let before = self.clone();
        match action {
            FilterAction::SetTab(tab) => self.tab = tab,
            FilterAction::SetSearch(text) => {
                // Cleaned, then cut with no ellipsis: a mark would become part
                // of the last word and match nothing.
                // A trailing space typed by the owner stays, so a field bound
                // to `search()` can take the next word.
                let mut clean: String = printable(&text, usize::MAX)
                    .chars()
                    .take(MAX_SEARCH_CHARS)
                    .collect();
                if !clean.is_empty()
                    && clean.chars().count() < MAX_SEARCH_CHARS
                    && text.ends_with(char::is_whitespace)
                {
                    clean.push(' ');
                }
                self.search = clean;
            }
            FilterAction::SetFolder(folder) => self.folder = folder,
            FilterAction::SetStatus(status) => self.status = status,
            FilterAction::ClearFilters => {
                self.search.clear();
                self.folder = None;
                self.status = None;
            }
        }
        *self != before
    }

    /// Whether `row`, in the group `group`, passes the tab, the folder, the
    /// status and the search. The search matches the title and the preview,
    /// ignoring case, over words (every word of the search must occur).
    pub fn accepts(&self, group: TaskGroupKey, row: &TaskRow) -> bool {
        if self.tab == SidebarTab::NeedsYou && !row.needs_you() {
            return false;
        }
        if self.folder.is_some_and(|f| f != group) {
            return false;
        }
        if self.status.is_some_and(|s| !s.matches(row.phase())) {
            return false;
        }
        let hay = format!(
            "{} {}",
            row.title.as_deref().unwrap_or(""),
            row.preview.as_deref().unwrap_or("")
        )
        .to_lowercase();
        self.search
            .to_lowercase()
            .split_whitespace()
            .all(|w| hay.contains(w))
    }
}
