//! The skills row of the sidebar: a count that is not known is a mark, never a zero.

use crate::{Action, Badge, Section, ShellState};

#[test]
fn an_unknown_skills_count_shows_the_mark_and_never_a_zero() {
    let mut s = ShellState::new();
    assert_eq!(s.skills_new, Badge::Unknown, "a new shell");
    assert!(s.badge_unknown(Section::SkillsAndTools));
    assert_eq!(s.badge_text(Section::SkillsAndTools).as_deref(), Some("?"));
    s.apply(Action::SetSkillsNew(Badge::Count(0)));
    assert!(!s.badge_unknown(Section::SkillsAndTools));
    assert_eq!(s.badge_text(Section::SkillsAndTools), None, "a known zero");
    s.apply(Action::SetSkillsNew(Badge::Count(3)));
    assert_eq!(
        s.badge_text(Section::SkillsAndTools).as_deref(),
        Some("3 new")
    );
    s.apply(Action::SetSkillsNew(Badge::Unknown));
    assert_eq!(s.badge_text(Section::SkillsAndTools).as_deref(), Some("?"));
    // The rows with no count never read as unknown.
    assert!(!s.badge_unknown(Section::NewTask));
    assert!(!s.badge_unknown(Section::Search));
}

#[test]
fn an_unknown_automations_count_shows_the_mark_and_never_a_zero() {
    let mut s = ShellState::new();
    assert_eq!(s.automations_on, Badge::Unknown, "a new shell");
    assert!(s.badge_unknown(Section::Automations));
    assert_eq!(s.badge_text(Section::Automations).as_deref(), Some("?"));
    s.apply(Action::SetAutomationsOn(Badge::Count(0)));
    assert!(!s.badge_unknown(Section::Automations));
    assert_eq!(s.badge_text(Section::Automations), None, "a known zero");
    s.apply(Action::SetAutomationsOn(Badge::Count(2)));
    assert_eq!(s.badge_text(Section::Automations).as_deref(), Some("2 on"));
    s.apply(Action::SetAutomationsOn(Badge::Unknown));
    assert_eq!(s.badge_text(Section::Automations).as_deref(), Some("?"));
}

#[test]
fn an_unknown_approvals_list_shows_a_mark_not_a_zero() {
    let mut s = ShellState::new();
    assert_eq!(s.approvals_pending, Badge::Unknown, "a new shell");
    assert_eq!(s.badge_text(Section::Approvals).as_deref(), Some("?"));
    s.apply(Action::SetApprovalsPending(Badge::Count(0)));
    assert_eq!(s.badge_text(Section::Approvals), None, "a known zero");
    s.apply(Action::SetApprovalsPending(Badge::Unknown));
    assert_eq!(s.badge(Section::Approvals), None);
    assert!(s.badge_unknown(Section::Approvals));
    assert_eq!(s.badge_text(Section::Approvals).as_deref(), Some("?"));
    s.apply(Action::SetApprovalsPending(Badge::Count(3)));
    assert_eq!(s.badge_text(Section::Approvals).as_deref(), Some("3"));
    s.apply(Action::SetAutomationsOn(Badge::Count(2)));
    assert_eq!(s.badge_text(Section::Automations).as_deref(), Some("2 on"));
}

#[test]
fn an_unknown_discussions_count_shows_the_mark_and_never_a_zero() {
    let mut s = ShellState::new();
    assert_eq!(s.discussions_need_you, Badge::Unknown, "a new shell");
    assert_eq!(s.badge_text(Section::Discussions).as_deref(), Some("?"));
    s.apply(Action::SetDiscussionsNeedYou(Badge::Count(0)));
    assert_eq!(s.badge_text(Section::Discussions), None, "a known zero");
    s.apply(Action::SetDiscussionsNeedYou(Badge::Count(1)));
    assert_eq!(
        s.badge_text(Section::Discussions).as_deref(),
        Some("1 needs you")
    );
    s.apply(Action::SetDiscussionsNeedYou(Badge::Unknown));
    assert_eq!(s.badge(Section::Discussions), None);
    assert!(s.badge_unknown(Section::Discussions));
}

#[test]
fn counts_read_as_on_the_board() {
    use crate::strings::badge_label;
    assert_eq!(badge_label(Section::Approvals, 1), "1");
    assert_eq!(badge_label(Section::Automations, 2), "2 on");
    assert_eq!(badge_label(Section::Discussions, 1), "1 needs you");
    assert_eq!(badge_label(Section::SkillsAndTools, 2), "2 new");
}
