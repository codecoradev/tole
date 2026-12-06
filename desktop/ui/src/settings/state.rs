//! What the Settings pages hold in the shell, and the presses they record.
//!
//! The pages are a function of the model's [`SettingsState`]. They are read
//! only: the presses they have are the model's own (open, a group, a helper)
//! and "Read again", which only records a request for the host to take (the
//! work is the app's, off the UI thread), like Refresh on the Skills page.

use tole_desktop_model::settings::{Group, SettingsFeed, SettingsState};
use tole_desktop_model::strings;

use crate::model::ShellModel;

/// The pages' value and its recorded press.
#[derive(Debug, Clone, Default)]
pub struct SettingsUi {
    /// Whether the pages are open, the group and helper picked, and what the
    /// serve said at the last read.
    pub page: SettingsState,
    refresh: bool,
}

impl ShellModel {
    /// The Settings are on screen.
    pub fn settings_open(&self) -> bool {
        self.settings.page.is_open()
    }

    /// The gear: open the Settings where they were left, or give the main
    /// area back when they are open. Opening takes the area from a task (the
    /// task stays open). It does not read anything: the page hook of the host
    /// reads the serve once when it sees the page open.
    pub fn toggle_settings(&mut self) {
        if self.settings.page.is_open() {
            self.settings.page.close();
        } else {
            self.settings.page.open(None);
            self.task.leave();
            self.approvals.forget_refusal();
        }
    }

    /// A press on an entry of the Settings navigation.
    pub fn select_settings_group(&mut self, group: Group) {
        self.settings.page.select_group(group);
    }

    /// A press on a helper of the list.
    pub fn pick_settings_helper(&mut self, at: usize) {
        self.settings.page.pick_helper(at);
    }

    /// "Read again" was pressed (the app reads the three routes; a second
    /// press before it did is still one request).
    pub fn request_settings_refresh(&mut self) {
        self.settings.refresh = true;
    }

    /// The owner's press of "Read again", once.
    pub fn take_settings_refresh(&mut self) -> bool {
        std::mem::take(&mut self.settings.refresh)
    }

    /// The app's latest read. The group, the helper picked and whether the
    /// pages are open are the window's and stay.
    pub fn adopt_settings(&mut self, feed: &SettingsFeed) {
        self.settings.page.adopt(feed);
    }

    /// The path in the header: the app, then the page. The Settings add their
    /// group (`Tole / Settings / Safety`), a section or a folder is the
    /// shell's own.
    pub fn breadcrumb(&self) -> Vec<String> {
        if self.settings.page.is_open() {
            return vec![
                strings::APP_NAME.to_owned(),
                strings::settings::TITLE.to_owned(),
                self.settings.page.group().label().to_owned(),
            ];
        }
        self.state.breadcrumb()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::{Action, Section, ShellState};

    fn shell() -> ShellModel {
        ShellModel::new(ShellState::placeholder())
    }

    #[test]
    fn the_gear_opens_the_pages_and_a_second_press_gives_the_area_back() {
        let mut m = shell();
        assert!(!m.settings_open());
        m.toggle_settings();
        assert!(m.settings_open());
        assert_eq!(m.breadcrumb(), ["Tole", "Settings", "General"]);
        m.select_settings_group(Group::Safety);
        assert_eq!(m.breadcrumb(), ["Tole", "Settings", "Safety"]);
        m.toggle_settings();
        assert!(!m.settings_open());
        assert_eq!(m.breadcrumb(), m.state.breadcrumb());
        m.toggle_settings();
        assert_eq!(m.settings.page.group(), Group::Safety, "left where it was");
    }

    #[test]
    fn a_section_or_new_task_leaves_the_settings() {
        for action in [
            Action::SelectSection(Section::Approvals),
            Action::NewTask,
            Action::SelectSection(Section::NewTask),
        ] {
            let mut m = shell();
            m.toggle_settings();
            m.dispatch(action);
            assert!(!m.settings_open());
        }
    }

    #[test]
    fn read_again_is_recorded_once_however_often_it_is_pressed() {
        let mut m = shell();
        assert!(!m.take_settings_refresh());
        m.request_settings_refresh();
        m.request_settings_refresh();
        assert!(m.take_settings_refresh());
        assert!(!m.take_settings_refresh());
    }

    #[test]
    fn adopting_a_read_keeps_the_window_s_own_choices() {
        let mut m = shell();
        m.toggle_settings();
        m.select_settings_group(Group::Helpers);
        m.adopt_settings(&SettingsFeed::default());
        assert!(m.settings_open());
        assert_eq!(m.settings.page.group(), Group::Helpers);
    }
}
