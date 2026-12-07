//! The key of every element of the Skills and Connected tools page.
//!
//! Built from the model's own handles (a tab's place in `Tab::ALL`, a group's
//! name, a row's place in its list) and holding no word: what an owner reads
//! is each element's label, from the string table.

use tole_desktop_model::Tab;

pub const PAGE: &str = "skills-page";
pub const TITLE: &str = "skills-title";
pub const TABS: &str = "skills-tabs";
pub const REFRESH: &str = "skills-refresh";
pub const BODY: &str = "skills-body";
/// The line that stands in for rows: not read yet, reading, nothing waiting.
pub const NOTE: &str = "skills-note";
/// The failure that stands in for rows.
pub const FAILED: &str = "skills-failed";
/// The notes of an answer the server could read only in part.
pub const PARTIAL: &str = "skills-partial";
pub const FOOTNOTE: &str = "skills-footnote";
pub const TOOLS_LIST: &str = "tools-list";
pub const TOOLS_COLUMNS: &str = "tools-columns";

/// A tab of the page.
pub fn tab(tab: Tab) -> String {
    let at = Tab::ALL.iter().position(|t| *t == tab).unwrap_or(0);
    format!("skills-tab-{at}")
}

/// One group of the Skills tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Review,
    Approved,
    Blocked,
    Archived,
}

impl Group {
    /// The groups, in the order the page draws them.
    pub const ALL: [Group; 4] = [
        Group::Review,
        Group::Approved,
        Group::Blocked,
        Group::Archived,
    ];

    fn name(self) -> &'static str {
        match self {
            Group::Review => "review",
            Group::Approved => "approved",
            Group::Blocked => "blocked",
            Group::Archived => "archived",
        }
    }
}

/// The heading of a group.
pub fn group_heading(group: Group) -> String {
    format!("skills-heading-{}", group.name())
}

/// The list of a group.
pub fn group_list(group: Group) -> String {
    format!("skills-group-{}", group.name())
}

/// A card of a group's list.
pub fn card(group: Group, at: usize) -> String {
    format!("skills-card-{}-{at}", group.name())
}

/// The "Copy the command" button of the `at`-th offer of the tab on show.
pub fn copy(at: usize) -> String {
    format!("skills-copy-{at}")
}

/// A card of the tools list.
pub fn tool_card(at: usize) -> String {
    format!("tools-card-{at}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_of_the_same_kind_never_collide() {
        let mut keys: Vec<String> = Tab::ALL.iter().map(|t| tab(*t)).collect();
        for g in Group::ALL {
            keys.push(group_heading(g));
            keys.push(group_list(g));
            keys.extend((0..3).map(|n| card(g, n)));
        }
        keys.extend((0..3).map(tool_card));
        keys.extend((0..3).map(copy));
        let unique: HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
    }
}
