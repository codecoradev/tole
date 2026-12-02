//! What the sidebar list shows under a filter: the visible groups, the counts
//! of the tabs and the keyboard order.

use super::filter::{SidebarFilter, SidebarTab};
use super::group::{TaskGroup, TaskGroupKey};
use crate::prefs::ViewPrefs;
use crate::skills::Badge;
use crate::strings;

/// The rows under a filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarView {
    /// The groups with the rows that pass. While the filter narrows the list
    /// (or the tab is Needs you) a group with no row is left out; otherwise
    /// every folder keeps its header.
    pub groups: Vec<TaskGroup>,
    /// All rows, whatever the filter (never narrowed by it).
    pub all: Badge,
    /// The rows in `Phase::WaitingApproval`, whatever the filter.
    pub needs_you: Badge,
}

impl SidebarView {
    /// The list is not known (the index has not answered): both counts are
    /// unknown, never zero, and nothing is listed.
    pub fn unknown() -> Self {
        SidebarView {
            groups: Vec::new(),
            all: Badge::Unknown,
            needs_you: Badge::Unknown,
        }
    }

    /// Filters `groups` (`None`: the list is not known).
    pub fn build(filter: &SidebarFilter, groups: Option<&[TaskGroup]>) -> Self {
        let Some(groups) = groups else {
            return SidebarView::unknown();
        };
        let rows = || groups.iter().flat_map(|g| g.rows.iter());
        let all = Badge::Count(rows().count());
        let needs_you = Badge::Count(rows().filter(|r| r.needs_you()).count());
        let narrowed = filter.is_narrowed() || filter.tab == SidebarTab::NeedsYou;
        let shown = groups
            .iter()
            .map(|g| TaskGroup {
                key: g.key,
                rows: g
                    .rows
                    .iter()
                    .filter(|r| filter.accepts(g.key, r))
                    .cloned()
                    .collect(),
            })
            .filter(|g| !narrowed || !g.rows.is_empty())
            .collect();
        SidebarView {
            groups: shown,
            all,
            needs_you,
        }
    }

    /// The count beside a tab: a real count above zero, the unknown mark for an
    /// unknown list, nothing for zero.
    pub fn tab_count_text(&self, tab: SidebarTab) -> Option<String> {
        match (tab, self.all, self.needs_you) {
            (SidebarTab::All, badge, _) | (SidebarTab::NeedsYou, _, badge) => match badge {
                Badge::Unknown => Some(strings::BADGE_UNKNOWN.to_owned()),
                Badge::Count(n) => (n > 0).then(|| n.to_string()),
            },
        }
    }

    /// Nothing to list while the list is known: the view says "no match" when
    /// the filter narrows, "no tasks" otherwise.
    pub fn is_empty_result(&self) -> bool {
        self.all != Badge::Unknown && self.groups.iter().all(|g| g.rows.is_empty())
    }

    /// The controls Tab visits, first to last: search, filter, the tabs, then
    /// each group followed by its rows (a collapsed group's rows are not
    /// stops).
    pub fn stops(&self, prefs: &ViewPrefs) -> Vec<SidebarStop> {
        let mut order = vec![SidebarStop::Search, SidebarStop::Filter];
        order.extend(SidebarTab::ALL.map(SidebarStop::Tab));
        for g in &self.groups {
            order.push(SidebarStop::Group(g.key));
            let collapsed = matches!(g.key, TaskGroupKey::Folder(id) if prefs.is_collapsed(id));
            if !collapsed {
                order.extend(g.rows.iter().map(|r| SidebarStop::Row(r.id.clone())));
            }
        }
        order
    }
}

/// A control of the sidebar list that takes keyboard focus. It is its own type,
/// not a [`crate::FocusTarget`] variant, because a row is named by its session
/// id and `FocusTarget` is `Copy` (the window uses it as a map key).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SidebarStop {
    Search,
    Filter,
    Tab(SidebarTab),
    Group(TaskGroupKey),
    Row(String),
}
