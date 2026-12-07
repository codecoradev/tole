//! The sidebar sections of the app shell (design board S2).

/// A top-level page the sidebar can show. The words come from
/// [`crate::strings`], never from this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    NewTask,
    Search,
    Approvals,
    Automations,
    Discussions,
    SkillsAndTools,
    /// The app's own settings. The last rail tile by placement (the view puts
    /// it at the bottom, under the connection ring), not by `ALL` order: the
    /// keyboard order of the sections keeps it out of the task sections'
    /// cycle until its page exists (#1035).
    Settings,
}

impl Section {
    /// Every section in sidebar order.
    pub const ALL: [Section; 6] = [
        Section::NewTask,
        Section::Search,
        Section::Approvals,
        Section::Automations,
        Section::Discussions,
        Section::SkillsAndTools,
    ];

    /// Every rail tile in draw order: `ALL`, then Settings at the bottom
    /// (owner decision of 2026-12-03: the bottom group of the rail is the
    /// ring and the gauge, with Settings the last tile under them).
    pub const RAIL: [Section; 7] = [
        Section::NewTask,
        Section::Search,
        Section::Approvals,
        Section::Automations,
        Section::Discussions,
        Section::SkillsAndTools,
        Section::Settings,
    ];

    /// Position in the rail's draw order (`RAIL`; `ALL` is its first six).
    /// A variant outside the rail's task cycle sits after it.
    pub fn index(self) -> usize {
        Section::RAIL
            .iter()
            .position(|s| *s == self)
            .expect("every variant is listed in RAIL")
    }

    /// Whether a count on this row asks something of the owner (an approval
    /// to answer, a discussion that needs them) rather than just informing.
    pub fn asks_owner(self) -> bool {
        matches!(self, Section::Approvals | Section::Discussions)
    }

    /// Whether selecting this section is wired to a page yet. Settings has no
    /// page (#1035): its tile draws, its press is a no-op the view may refuse,
    /// and the keyboard order skips it.
    pub fn has_page(self) -> bool {
        !matches!(self, Section::Settings)
    }

    /// The section after this one, wrapping around the task cycle (keyboard
    /// navigation). Settings is not in the cycle: it has no page yet (#1035),
    /// and its tile is reached by Tab, not by this order.
    pub fn next(self) -> Section {
        match self {
            Section::Settings => Section::NewTask,
            other => Section::ALL[(other.index() + 1) % Section::ALL.len()],
        }
    }

    /// The section before this one, wrapping around the task cycle.
    pub fn prev(self) -> Section {
        match self {
            Section::Settings => Section::SkillsAndTools,
            other => Section::ALL[(other.index() + Section::ALL.len() - 1) % Section::ALL.len()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lists_each_variant_once_in_index_order() {
        for (i, s) in Section::ALL.iter().enumerate() {
            assert_eq!(s.index(), i);
        }
    }

    #[test]
    fn only_approvals_and_discussions_ask_the_owner() {
        let asking: Vec<_> = Section::ALL
            .into_iter()
            .filter(|s| s.asks_owner())
            .collect();
        assert_eq!(asking, [Section::Approvals, Section::Discussions]);
    }

    #[test]
    fn next_and_prev_wrap() {
        assert_eq!(Section::NewTask.prev(), Section::SkillsAndTools);
        assert_eq!(Section::SkillsAndTools.next(), Section::NewTask);
        for s in Section::ALL {
            assert_eq!(s.next().prev(), s);
        }
    }
}
