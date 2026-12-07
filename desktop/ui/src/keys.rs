//! The key of every element of the shell.
//!
//! A key names an element for Rune (focus, hit tests, the accessibility tree's
//! `key`) and for the tests that look an element up. They are built from the
//! model's own handles (a section's index, a folder id, a session id) and
//! hold no word: the words an owner reads are the elements' labels, from the
//! string table.

use tole_desktop_model::{
    FolderId, Section, SidebarFilter, SidebarTab, StatusFilter, TaskGroupKey,
};

pub const RAIL: &str = "rail";
pub const RING: &str = "rail-connection";
pub const GAUGE: &str = "rail-usage";
pub const HEADER: &str = "header";
pub const SIDEBAR_TOGGLE: &str = "sidebar-toggle";
pub const BREADCRUMB: &str = "breadcrumb";
pub const PAGE_TITLE: &str = "page-title";
pub const MAIN: &str = "main";
pub const SIDEBAR: &str = "sidebar";
pub const SAMPLE_NOTE: &str = "sidebar-sample-note";
pub const SEARCH: &str = "sidebar-search";
pub const SEARCH_INPUT: &str = "sidebar-search-input";
pub const TABS: &str = "sidebar-tabs";
pub const FILTER: &str = "sidebar-filter";
pub const LIST: &str = "sidebar-list";
pub const LIST_EMPTY: &str = "sidebar-list-empty";
/// The sentence under the list about how far it can be trusted.
pub const LIST_NOTE: &str = "sidebar-list-note";
pub const STATUS_LINE: &str = "status-line";
pub const NOTICE: &str = "notice";
pub const NOTICE_TEXT: &str = "notice-text";
pub const NOTICE_ACTION: &str = "notice-action";
pub const HOME_START: &str = "home-start";
/// The line under the composer that says why the last try did nothing.
pub const HOME_PROBLEM: &str = "home-problem";
/// The line under the composer while a task is being made.
pub const HOME_STARTING: &str = "home-starting";
/// The card of the home page's composer.
pub const HOME_COMPOSER: &str = "home-composer";
/// The box where the first message is written.
pub const HOME_INPUT: &str = "home-composer-input";
/// The folder the task will work in, in the card.
pub const HOME_CHIP: &str = "home-composer-folder";
/// The hint beside Start.
pub const HOME_KEYS: &str = "home-composer-keys";
/// The group of starter cards.
pub const HOME_STARTERS: &str = "home-starters";

/// A rail tile.
pub fn section(section: Section) -> String {
    format!("rail-section-{}", section.index())
}

/// A tab above the list.
pub fn tab(tab: SidebarTab) -> String {
    let at = SidebarTab::ALL.iter().position(|t| *t == tab).unwrap_or(0);
    format!("sidebar-tab-{at}")
}

/// A status filter chip.
pub fn status_filter(status: StatusFilter) -> String {
    let at = StatusFilter::ALL
        .iter()
        .position(|s| *s == status)
        .unwrap_or(0);
    format!("sidebar-filter-{at}")
}

/// The chip Tab lands on in the filter group: the one that is on, else the
/// first (a focus group's Tab stop is its selected member).
pub fn filter_stop(filter: &SidebarFilter) -> String {
    status_filter(filter.status.unwrap_or(StatusFilter::ALL[0]))
}

/// A group header of the list.
pub fn group(key: TaskGroupKey) -> String {
    match key {
        TaskGroupKey::Folder(id) => format!("sidebar-group-{}", id.0),
        TaskGroupKey::QuickChats => "sidebar-group-quick".to_owned(),
    }
}

/// The "new task" action of a group header.
pub fn group_new_task(folder: FolderId) -> String {
    format!("sidebar-group-new-task-{}", folder.0)
}

/// A task row.
pub fn row(id: &str) -> String {
    format!("sidebar-row-{id}")
}

/// A folder chip of the home page.
pub fn home_folder(id: FolderId) -> String {
    format!("home-folder-{}", id.0)
}

/// A starter card of the home page, by its place.
pub fn home_starter(at: usize) -> String {
    format!("home-starter-{at}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_of_the_same_kind_never_collide() {
        let mut keys: Vec<String> = Section::ALL.iter().map(|s| section(*s)).collect();
        keys.extend(SidebarTab::ALL.iter().map(|t| tab(*t)));
        keys.extend(StatusFilter::ALL.iter().map(|s| status_filter(*s)));
        keys.push(group(TaskGroupKey::QuickChats));
        keys.push(group(TaskGroupKey::Folder(FolderId(1))));
        keys.push(group_new_task(FolderId(1)));
        let unique: HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
    }

    #[test]
    fn the_filter_stop_is_the_chip_that_is_on_or_the_first() {
        let mut filter = SidebarFilter::default();
        assert_eq!(filter_stop(&filter), status_filter(StatusFilter::ALL[0]));
        filter.status = Some(StatusFilter::Done);
        assert_eq!(filter_stop(&filter), status_filter(StatusFilter::Done));
    }
}
