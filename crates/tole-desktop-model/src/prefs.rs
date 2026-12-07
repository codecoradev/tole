//! View preferences of the desktop (#1376, shell reference section 9, decision
//! 6): the sidebar width, the collapsed folder groups and the last section.
//!
//! The model holds the values, the clamp and the reducer only. Reading and
//! writing them (a small file in the app's own config directory) is the
//! desktop process's job and is not here; [`ViewPrefs::restored`] is the way a
//! stored value comes back in, clamped like any other. They are desktop-only
//! state: no serve route carries them (docs/faces.md).

use crate::{Folder, FolderId, Section};

/// Narrowest sidebar, in logical pixels (a 272 px row plus its padding).
pub const SIDEBAR_MIN_WIDTH: u32 = 240;
/// Widest sidebar.
pub const SIDEBAR_MAX_WIDTH: u32 = 480;
/// The width of a first launch.
pub const SIDEBAR_DEFAULT_WIDTH: u32 = 288;
/// The body the window keeps beside the sidebar: the sidebar never takes more
/// than the window less this.
pub const BODY_MIN_WIDTH: u32 = 480;

/// A width the sidebar may have in a window `window_width` wide: within
/// [`SIDEBAR_MIN_WIDTH`] and [`SIDEBAR_MAX_WIDTH`], and leaving
/// [`BODY_MIN_WIDTH`] for the body. In a window too small for both, the
/// minimum wins (the owner can hide the sidebar instead).
pub fn clamp_sidebar_width(width: u32, window_width: u32) -> u32 {
    let room = window_width.saturating_sub(BODY_MIN_WIDTH);
    let max = SIDEBAR_MAX_WIDTH.min(room).max(SIDEBAR_MIN_WIDTH);
    width.clamp(SIDEBAR_MIN_WIDTH, max)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrefsAction {
    /// The owner dragged the sidebar edge; `window_width` is the window now.
    ResizeSidebar { width: u32, window_width: u32 },
    /// The window changed size: the sidebar may no longer fit.
    WindowResized { window_width: u32 },
    /// Collapse the group if open, open it if collapsed.
    ToggleGroup(FolderId),
    /// A section was opened.
    SelectSection(Section),
    /// A folder was removed: its entry goes.
    ForgetFolder(FolderId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewPrefs {
    sidebar_width: u32,
    collapsed: Vec<FolderId>,
    last_section: Section,
}

impl Default for ViewPrefs {
    fn default() -> Self {
        ViewPrefs {
            sidebar_width: SIDEBAR_DEFAULT_WIDTH,
            collapsed: Vec::new(),
            last_section: Section::NewTask,
        }
    }
}

impl ViewPrefs {
    /// Values read back from the stored file: anything out of range is clamped
    /// (width), dropped (a duplicate id) or reset (a section index past the
    /// list), so a hand-edited file cannot break the window.
    pub fn restored(
        width: u32,
        collapsed: &[u32],
        section_index: usize,
        window_width: u32,
    ) -> Self {
        let mut prefs = ViewPrefs {
            sidebar_width: clamp_sidebar_width(width, window_width),
            last_section: Section::ALL
                .get(section_index)
                .copied()
                .unwrap_or(Section::NewTask),
            ..ViewPrefs::default()
        };
        for id in collapsed {
            prefs.collapse(FolderId(*id));
        }
        prefs
    }

    pub fn sidebar_width(&self) -> u32 {
        self.sidebar_width
    }

    pub fn last_section(&self) -> Section {
        self.last_section
    }

    pub fn is_collapsed(&self, id: FolderId) -> bool {
        self.collapsed.contains(&id)
    }

    /// The collapsed groups, for the host to store.
    pub fn collapsed(&self) -> &[FolderId] {
        &self.collapsed
    }

    fn collapse(&mut self, id: FolderId) {
        if !self.is_collapsed(id) {
            self.collapsed.push(id);
        }
    }

    /// Applies one action. Whether the preferences changed (the host then
    /// stores them).
    pub fn apply(&mut self, action: PrefsAction) -> bool {
        let before = self.clone();
        match action {
            PrefsAction::ResizeSidebar {
                width,
                window_width,
            } => self.sidebar_width = clamp_sidebar_width(width, window_width),
            PrefsAction::WindowResized { window_width } => {
                self.sidebar_width = clamp_sidebar_width(self.sidebar_width, window_width);
            }
            PrefsAction::ToggleGroup(id) => {
                if self.is_collapsed(id) {
                    self.collapsed.retain(|c| *c != id);
                } else {
                    self.collapse(id);
                }
            }
            PrefsAction::SelectSection(section) => self.last_section = section,
            PrefsAction::ForgetFolder(id) => self.collapsed.retain(|c| *c != id),
        }
        *self != before
    }

    /// Drops the entries of folders that no longer exist (after a folder list
    /// is replaced). Whether anything was dropped.
    pub fn sync_folders(&mut self, folders: &[Folder]) -> bool {
        let n = self.collapsed.len();
        self.collapsed
            .retain(|c| folders.iter().any(|f| f.id == *c));
        self.collapsed.len() != n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, ShellState};

    const WIDE: u32 = 1440;

    #[test]
    fn the_default_is_inside_the_limits_and_a_first_launch_has_it() {
        const {
            assert!(
                SIDEBAR_MIN_WIDTH <= SIDEBAR_DEFAULT_WIDTH
                    && SIDEBAR_DEFAULT_WIDTH <= SIDEBAR_MAX_WIDTH
            )
        };
        let p = ViewPrefs::default();
        assert_eq!(p.sidebar_width(), SIDEBAR_DEFAULT_WIDTH);
        assert_eq!(p.last_section(), Section::NewTask);
        assert!(p.collapsed().is_empty());
    }

    #[test]
    fn a_resize_is_clamped_to_the_limits() {
        let mut p = ViewPrefs::default();
        p.apply(PrefsAction::ResizeSidebar {
            width: 10,
            window_width: WIDE,
        });
        assert_eq!(p.sidebar_width(), SIDEBAR_MIN_WIDTH);
        p.apply(PrefsAction::ResizeSidebar {
            width: 9000,
            window_width: WIDE,
        });
        assert_eq!(p.sidebar_width(), SIDEBAR_MAX_WIDTH);
        p.apply(PrefsAction::ResizeSidebar {
            width: 300,
            window_width: WIDE,
        });
        assert_eq!(p.sidebar_width(), 300);
    }

    #[test]
    fn a_width_that_cannot_fit_the_window_is_clamped_on_resize() {
        let mut p = ViewPrefs::default();
        p.apply(PrefsAction::ResizeSidebar {
            width: 480,
            window_width: 800,
        });
        assert_eq!(p.sidebar_width(), 800 - BODY_MIN_WIDTH);
        p.apply(PrefsAction::ResizeSidebar {
            width: 480,
            window_width: 100,
        });
        assert_eq!(
            p.sidebar_width(),
            SIDEBAR_MIN_WIDTH,
            "the minimum wins in a tiny window"
        );
        assert_eq!(clamp_sidebar_width(300, 0), SIDEBAR_MIN_WIDTH);
    }

    #[test]
    fn shrinking_the_window_pulls_the_sidebar_in_and_growing_it_does_not_widen_it() {
        let mut p = ViewPrefs::default();
        p.apply(PrefsAction::ResizeSidebar {
            width: 440,
            window_width: WIDE,
        });
        assert!(p.apply(PrefsAction::WindowResized { window_width: 800 }));
        assert_eq!(p.sidebar_width(), 320);
        assert!(!p.apply(PrefsAction::WindowResized { window_width: WIDE }));
        assert_eq!(p.sidebar_width(), 320);
    }

    #[test]
    fn groups_toggle_by_folder_id_and_a_removed_folder_drops_its_entry() {
        let (a, b) = (FolderId(1), FolderId(2));
        let mut p = ViewPrefs::default();
        assert!(p.apply(PrefsAction::ToggleGroup(a)));
        assert!(p.apply(PrefsAction::ToggleGroup(b)));
        assert!(p.is_collapsed(a) && p.is_collapsed(b));
        assert!(p.apply(PrefsAction::ToggleGroup(a)));
        assert!(!p.is_collapsed(a));
        assert!(p.apply(PrefsAction::ForgetFolder(b)));
        assert!(p.collapsed().is_empty());
        assert!(!p.apply(PrefsAction::ForgetFolder(b)), "nothing to drop");
    }

    #[test]
    fn syncing_with_the_folder_list_drops_entries_of_folders_that_are_gone() {
        let mut shell = ShellState::new();
        shell.apply(Action::AddFolder {
            name: "A".into(),
            path: "/a".into(),
        });
        shell.apply(Action::AddFolder {
            name: "B".into(),
            path: "/b".into(),
        });
        let (a, b) = (shell.folders[0].id, shell.folders[1].id);
        let mut p = ViewPrefs::default();
        p.apply(PrefsAction::ToggleGroup(a));
        p.apply(PrefsAction::ToggleGroup(b));
        p.apply(PrefsAction::ToggleGroup(FolderId(99)));
        shell.apply(Action::RemoveFolder(a));
        assert!(p.sync_folders(&shell.folders));
        assert_eq!(p.collapsed(), [b]);
        assert!(!p.sync_folders(&shell.folders));
    }

    #[test]
    fn the_last_section_is_kept() {
        let mut p = ViewPrefs::default();
        assert!(p.apply(PrefsAction::SelectSection(Section::Approvals)));
        assert!(!p.apply(PrefsAction::SelectSection(Section::Approvals)));
        assert_eq!(p.last_section(), Section::Approvals);
    }

    #[test]
    fn stored_values_are_clamped_deduplicated_and_reset_when_out_of_range() {
        let p = ViewPrefs::restored(5, &[3, 3, 4], 2, WIDE);
        assert_eq!(p.sidebar_width(), SIDEBAR_MIN_WIDTH);
        assert_eq!(p.collapsed(), [FolderId(3), FolderId(4)]);
        assert_eq!(p.last_section(), Section::Approvals);
        let bad = ViewPrefs::restored(u32::MAX, &[], 99, 700);
        assert_eq!(
            bad.sidebar_width(),
            SIDEBAR_MIN_WIDTH.max(700 - BODY_MIN_WIDTH)
        );
        assert_eq!(bad.last_section(), Section::NewTask);
    }
}
