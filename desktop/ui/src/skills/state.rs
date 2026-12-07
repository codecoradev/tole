//! What the page holds and the presses it records.
//!
//! The page is a function of the model's [`SkillsPane`] (the page state plus
//! whether a call of each route is out). The page is read-only, as the model
//! is: there is no press that approves a skill, archives one or trusts a tool
//! (approval is a terminal command, `tole skills approve` and `tole plugin
//! approve`, and the page says so). The presses it has are the model's own: a
//! tab (`SkillsPageState::select_tab`) and Refresh, which only records the
//! request for the host to take, like `ShellModel::take_start`: the work is
//! the app's, off the UI thread. "Copy the command" writes the clipboard in
//! its own handler and only remembers that it was pressed (`skills_copied`).

use tole_desktop_model::{Action, SkillsPane, Tab};

use crate::model::ShellModel;

/// The page's values and its recorded press.
#[derive(Debug, Clone, Default)]
pub struct SkillsUi {
    /// The page as the app read it last, with the tab the owner chose.
    pub pane: SkillsPane,
    refresh: bool,
    /// The command the owner last copied, while its button still says so.
    copied: Option<String>,
}

impl ShellModel {
    /// A press on a tab of the Skills and tools page.
    pub fn select_skills_tab(&mut self, tab: Tab) {
        self.skills.copied = None;
        self.skills.pane.page.select_tab(tab);
    }

    /// The "Copy the command" button of a card was pressed with `command` on
    /// it: the button says "Copied" from now on. The text goes to the system
    /// clipboard through the press handler; nothing is run or sent, so there
    /// is no call for the host to take.
    pub fn skills_copied(&mut self, command: &str) {
        self.skills.copied = Some(command.to_owned());
    }

    /// Whether the button of `command` was the last pressed (and the page has
    /// not been read again or changed tab since).
    pub fn skills_copied_is(&self, command: &str) -> bool {
        self.skills.copied.as_deref() == Some(command)
    }

    /// Refresh was pressed (the app reads both routes again; a second press
    /// before it did is still one request).
    pub fn request_skills_refresh(&mut self) {
        self.skills.copied = None;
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
        // "Copied" stays while the page still offers that command (a read that
        // changed nothing, as the host makes on any change of the app) and goes
        // when the card it was pressed on is not there any more.
        let offers = self.skills.pane.copy_offers();
        if !self
            .skills
            .copied
            .as_ref()
            .is_some_and(|c| offers.iter().any(|o| &o.command == c))
        {
            self.skills.copied = None;
        }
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
