//! The Skills and tools page: the driver's page in, Refresh out.
//!
//! The page is read-only (approving a skill and trusting a tool are terminal
//! commands the page says so about), so the only press is Refresh: it goes to
//! `Source::refresh_skills` once per press and the result is the next page the
//! driver gives (`ShellModel::adopt_skills`, which keeps the owner's tab and
//! writes the sidebar's count by the model's rule). A source with no such page
//! is the page that was not read.

use tole_desktop_model::{Section, SkillsPane};

use crate::hooks::Frame;

/// What the page keeps between two pumps.
#[derive(Debug, Default)]
pub struct Skills {
    stale: bool,
    shown: bool,
}

impl Skills {
    /// Both directions, once per pump.
    pub fn run(&mut self, f: &mut Frame<'_>) {
        if f.shell.take_skills_refresh() {
            f.source.refresh_skills();
        }
        let on_page = f.shell.state.section == Section::SkillsAndTools;
        self.stale |= f.changed || (on_page && !self.shown);
        self.shown = on_page;
        if on_page && self.stale {
            let pane: SkillsPane = f.source.skills_page().unwrap_or_default();
            f.shell.adopt_skills(pane);
            f.dirty = true;
            self.stale = false;
        }
    }
}
