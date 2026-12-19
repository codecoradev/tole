//! The scenes of the Done moment (board S12, "All done") and of the Files tab
//! with its "Open the folder": what a task that finished says it made, in each
//! state the model can be in, with no serve behind them. The files are sample
//! data; the words, the assurance and the bounds are the model's.

use tole_desktop_model::task::PanelTab;
use tole_desktop_model::{Action, ConnectionStatus, OpenOutcome, RawTaskRow, ShellState};

use super::fixtures::{
    edited, hostile_panel, only_read, ran_programs, wrote_many, wrote_report, FOLDER_NAME,
    FOLDER_PATH,
};
use super::sim::TaskSim;
use crate::scenes::{model_of, Scene};

const TASK: &str = "t-1";
const BOARD: &str = "s12-moments.png";

/// A window on a real folder, connected, that lists the task `t-1` in it: the
/// shape in which the model knows the task's folder.
fn with_folder() -> crate::ShellModel {
    let mut state = ShellState::placeholder();
    state.apply(Action::AddFolder {
        name: FOLDER_NAME.to_owned(),
        path: FOLDER_PATH.to_owned(),
    });
    state.apply(Action::SetConnectionStatus(ConnectionStatus::Connected));
    let mut model = model_of(state);
    let task = RawTaskRow {
        id: TASK.to_owned(),
        folder: FOLDER_PATH.to_owned(),
        ..RawTaskRow::default()
    };
    model.groups = Some(model.state.task_groups(&[task], &[]));
    model
}

/// One task shown, in the window `model`, with `edit` applied to it.
fn scene(
    name: &'static str,
    mut model: crate::ShellModel,
    sim: TaskSim,
    edit: impl FnOnce(&mut crate::ShellModel),
) -> Scene {
    model.task.preview(vec![(TASK.to_owned(), sim)], Some(TASK));
    edit(&mut model);
    Scene {
        name,
        board: BOARD,
        model,
        focus: None,
    }
}

/// The scenes of the Done card and of the Files tab's folder button.
pub fn scenes() -> Vec<Scene> {
    let plain = || model_of(ShellState::placeholder());
    vec![
        scene(
            "task-done-report",
            with_folder(),
            wrote_report().sim(false),
            |_| {},
        ),
        scene(
            "task-done-details",
            with_folder(),
            edited().sim(false),
            |m| m.task.toggle_done_details(TASK),
        ),
        scene(
            "task-done-nothing-changed",
            with_folder(),
            only_read().sim(false),
            |_| {},
        ),
        scene(
            "task-done-look-only",
            with_folder(),
            only_read().sim(true),
            |_| {},
        ),
        scene(
            "task-done-programs",
            with_folder(),
            ran_programs().sim(false),
            |_| {},
        ),
        scene(
            "task-done-partly-read",
            with_folder(),
            wrote_report().sim(false).gave_up(),
            |_| {},
        ),
        scene(
            "task-done-many",
            with_folder(),
            wrote_many(12).sim(false),
            |_| {},
        ),
        scene(
            "task-done-no-folder",
            plain(),
            wrote_report().sim(false),
            |_| {},
        ),
        scene(
            "task-done-folder-missing",
            with_folder(),
            wrote_report().sim(false),
            |m| m.folder_opened(TASK, OpenOutcome::NotFound),
        ),
        scene(
            "task-done-hostile",
            with_folder(),
            hostile_panel().sim(false),
            |m| m.task.toggle_done_details(TASK),
        ),
        scene(
            "task-panel-files-folder",
            with_folder(),
            edited().sim(false),
            |m| m.task.select_panel_tab(TASK, PanelTab::Files),
        ),
        scene(
            "task-panel-files-folder-empty",
            with_folder(),
            only_read().sim(false),
            |m| m.task.select_panel_tab(TASK, PanelTab::Files),
        ),
        scene(
            "task-panel-files-folder-missing",
            with_folder(),
            edited().sim(false),
            |m| {
                m.task.select_panel_tab(TASK, PanelTab::Files);
                m.folder_opened(TASK, OpenOutcome::Failed);
            },
        ),
    ]
}
