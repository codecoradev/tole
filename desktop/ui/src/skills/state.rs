//! What the page holds and the presses it records.
//!
//! The page is a function of the model's [`SkillsPane`] (the page state plus
//! whether a call of each route is out). The page is read-only, as the model
//! is: there is no press that approves a skill, archives one or trusts a tool
//! (approval is a terminal command, `tole skills approve` and `tole plugin
//! approve`, and the page says so). The two presses it has are the model's
//! own: a tab (`SkillsPageState::select_tab`) and Refresh, which only
//! records the request for the host to take, like `ShellModel::take_start`:
//! the work is the app's, off the UI thread.

use tole_desktop_model::{Action, SkillsPane, Tab};

use crate::model::ShellModel;

/// The page's values and its recorded press.
#[derive(Debug, Clone, Default)]
pub struct SkillsUi {
    /// The page as the app read it last, with the tab the owner chose.
    pub pane: SkillsPane,
    refresh: bool,
}

impl ShellModel {
    /// A press on a tab of the Skills and tools page.
    pub fn select_skills_tab(&mut self, tab: Tab) {
        self.skills.pane.page.select_tab(tab);
    }

    /// Refresh was pressed (the app reads both routes again; a second press
    /// before it did is still one request).
    pub fn request_skills_refresh(&mut self) {
        self.skills.refresh = true;
    }

    /// The owner's press of Refresh, once.
    pub fn take_skills_refresh(&mut self) -> bool {
        std::mem::take(&mut self.skills.refresh)
    }

    /// The app's latest read of the page. It keeps the tab the owner chose
    /// (the tab is the window's, not the server's) and writes the sidebar's
    /// count of new skills and tools from the page, by the model's rule
    /// (`SkillsPageState::new_count`: both tabs added, unknown while either
    /// is, never a zero in its place).
    pub fn adopt_skills(&mut self, fresh: SkillsPane) {
        self.skills.pane.adopt(fresh);
        let count = self.skills.pane.page.new_count();
        self.dispatch(Action::SetSkillsNew(count));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::{Badge, RawTool, ShellState};

    fn tool(trust: &str, state: &str) -> RawTool {
        RawTool {
            trust: trust.into(),
            name: "cora".into(),
            state: state.into(),
            tier: "user".into(),
            source: None,
            version: None,
            approved_at: None,
            secrets: vec![],
            sandbox: "none".into(),
        }
    }

    #[test]
    fn a_tab_press_goes_to_the_models_page_state() {
        let mut m = ShellModel::default();
        assert_eq!(m.skills.pane.page.tab, Tab::Skills);
        m.select_skills_tab(Tab::ConnectedTools);
        assert_eq!(m.skills.pane.page.tab, Tab::ConnectedTools);
    }

    #[test]
    fn refresh_is_recorded_once_however_often_it_is_pressed() {
        let mut m = ShellModel::default();
        assert!(!m.take_skills_refresh());
        m.request_skills_refresh();
        m.request_skills_refresh();
        assert!(m.take_skills_refresh());
        assert!(!m.take_skills_refresh());
    }

    #[test]
    fn adopting_a_read_keeps_the_tab_and_writes_the_sidebar_count_from_the_models_rule() {
        let mut m = ShellModel::new(ShellState::placeholder());
        m.select_skills_tab(Tab::ConnectedTools);
        // The sample shell starts at a zero; a page nobody read says unknown.
        m.adopt_skills(SkillsPane::default());
        assert_eq!(m.state.skills_new, Badge::Unknown);
        let mut fresh = SkillsPane::default();
        fresh.page.skills_loaded(vec![], vec![], vec![], vec![]);
        m.adopt_skills(fresh.clone());
        assert_eq!(m.skills.pane.page.tab, Tab::ConnectedTools);
        assert_eq!(m.state.skills_new, Badge::Unknown, "tools are not read yet");
        fresh
            .page
            .tools_loaded(vec![tool("not_trusted", "unapproved")], vec![], false);
        m.adopt_skills(fresh);
        assert_eq!(m.state.skills_new, Badge::Count(1));
    }
}
