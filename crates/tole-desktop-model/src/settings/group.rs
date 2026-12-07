//! The five groups of the Settings page (boards S9, S10 and S16, and the
//! Usage and Advanced groups of the design's settings list).

use crate::strings::settings as words;

/// One group of the Settings navigation. Pressing one shows its page; the
/// order is the order the navigation lists them and Tab visits them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Group {
    #[default]
    General,
    Safety,
    Helpers,
    Usage,
    Advanced,
}

impl Group {
    /// Every group, in navigation order.
    pub const ALL: [Group; 5] = [
        Group::General,
        Group::Safety,
        Group::Helpers,
        Group::Usage,
        Group::Advanced,
    ];

    /// Position in [`Group::ALL`] (what an element key is made from).
    pub fn index(self) -> usize {
        Group::ALL
            .iter()
            .position(|g| *g == self)
            .expect("every variant is listed in ALL")
    }

    /// The name of the group: the navigation entry and the last part of the
    /// header's path.
    pub fn label(self) -> &'static str {
        words::group_label(self)
    }

    /// The line under the page's title.
    pub fn subtitle(self) -> &'static str {
        words::group_subtitle(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lists_each_group_once_in_index_order() {
        for (i, g) in Group::ALL.iter().enumerate() {
            assert_eq!(g.index(), i);
        }
    }

    #[test]
    fn every_group_has_words_of_its_own() {
        let labels: std::collections::HashSet<_> = Group::ALL.iter().map(|g| g.label()).collect();
        let lines: std::collections::HashSet<_> = Group::ALL.iter().map(|g| g.subtitle()).collect();
        assert_eq!(labels.len(), Group::ALL.len());
        assert_eq!(lines.len(), Group::ALL.len());
        assert_eq!(Group::default(), Group::General);
    }
}
