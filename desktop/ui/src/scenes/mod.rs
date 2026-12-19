//! The scenes of the shell: one per capture of the model
//! (`tole_desktop_model::shell_captures`), then a few states the captures do
//! not reach (the sidebar's filters and folding, the notice, the usage gauge).
//!
//! A scene is a name and a [`ShellModel`] (and, for a capture that presses
//! Tab, the element that holds focus afterwards). The state, the board and the
//! number of presses are the model's; nothing is decided here beyond which
//! sample rows a window with no serve shows ([`groups_for`]).

mod extra;

use tole_desktop_model::{shell_captures, Capture, ConnectionStatus, FocusTarget, ShellState};
use tole_desktop_model::{TaskGroup, TaskGroupKey};

use crate::fixtures::{sample_groups, SAMPLE_NOW_MS};
use crate::keys;
use crate::model::ShellModel;

/// One state of the shell to draw.
#[derive(Debug, Clone)]
pub struct Scene {
    /// The name `--scene` takes: lower case, digits and `-`.
    pub name: &'static str,
    /// The design board to compare it with (`""` for a state no board draws).
    pub board: &'static str,
    pub model: ShellModel,
    /// The key of the element that has keyboard focus, for a capture that
    /// presses Tab first.
    pub focus: Option<String>,
}

/// Every scene: the model's captures first, in the model's order.
pub fn all() -> Vec<Scene> {
    let mut scenes: Vec<Scene> = shell_captures().iter().map(capture).collect();
    scenes.extend(extra::scenes());
    scenes.extend(crate::home::scenes::scenes());
    scenes.extend(crate::approvals::scenes::scenes());
    scenes.extend(crate::automations::scenes::scenes());
    scenes.extend(crate::discussions::scenes::scenes());
    scenes.extend(crate::settings::scenes::scenes());
    scenes.extend(crate::skills::scenes::scenes());
    scenes.extend(crate::task::scenes::scenes());
    scenes.extend(crate::moment::scenes::scenes());
    scenes
}

/// The scene of a capture.
fn capture(c: &Capture) -> Scene {
    Scene {
        name: c.name,
        board: c.board,
        model: model_of(c.state.clone()),
        focus: focus_after(&c.state, c.keys.split_whitespace().count()),
    }
}

/// A shell around `state` with the rows [`groups_for`] picks.
pub fn model_of(state: ShellState) -> ShellModel {
    let mut model = ShellModel::new(state);
    model.groups = groups_for(&model.state);
    model.now_ms = SAMPLE_NOW_MS;
    model
}

/// The task list a scene shows, a fixture policy and not a rule: a window on
/// sample folders shows sample rows; one on real folders shows what a serve
/// that answered with no task would (the folders' headers and no row) when it
/// is connected, and a list that is not known (`None`) otherwise.
pub fn groups_for(state: &ShellState) -> Option<Vec<TaskGroup>> {
    if state.sample_data() {
        Some(sample_groups(state))
    } else if state.connection.status == ConnectionStatus::Connected {
        Some(state.task_groups(&[], &[]))
    } else {
        None
    }
}

/// Where keyboard focus is after `presses` presses of Tab, by the model's own
/// order (`ShellState::tab_order`); `None` for no press. A folder of that
/// order is, here, the header of its group in the list.
pub(crate) fn focus_after(state: &ShellState, presses: usize) -> Option<String> {
    let target = *state.tab_order().get(presses.checked_sub(1)?)?;
    Some(match target {
        FocusTarget::SidebarToggle => keys::SIDEBAR_TOGGLE.to_owned(),
        FocusTarget::Section(s) => keys::section(s),
        FocusTarget::Folder(id) => keys::group(TaskGroupKey::Folder(id)),
        FocusTarget::HomeFolder(id) => keys::home_folder(id),
        FocusTarget::HomeStart => keys::HOME_START.to_owned(),
        FocusTarget::SkillsTab(t) => crate::skills::keys::tab(t),
        FocusTarget::SkillsRefresh => crate::skills::keys::REFRESH.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn there_is_one_scene_per_capture_in_the_models_order_and_names_are_unique() {
        let scenes = all();
        let captures = shell_captures();
        for (scene, c) in scenes.iter().zip(&captures) {
            assert_eq!(scene.name, c.name);
            assert_eq!(scene.board, c.board);
            assert_eq!(scene.model.state, c.state);
        }
        assert!(scenes.len() > captures.len(), "the extra scenes follow");
        let names: HashSet<_> = scenes.iter().map(|s| s.name).collect();
        assert_eq!(names.len(), scenes.len());
        assert!(!names.contains("hostile") && !names.contains("shell"));
    }

    #[test]
    fn a_focus_capture_names_the_control_the_model_says_tab_reaches() {
        let scenes = all();
        let focus = |name: &str| {
            scenes
                .iter()
                .find(|s| s.name == name)
                .and_then(|s| s.focus.clone())
        };
        assert_eq!(
            focus("shell-focus-sidebar-toggle").as_deref(),
            Some(keys::SIDEBAR_TOGGLE)
        );
        assert!(focus("shell-focus-new-task").as_deref() == Some(keys::HOME_START));
        assert!(focus("shell-preview").is_none());
        let folder = focus("shell-focus-first-folder").unwrap();
        assert!(folder.starts_with("sidebar-group-"), "{folder}");
    }
}
