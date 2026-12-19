//! The scenes of the task page: states of board S3 read from the sample scripts
//! of [`super::fixtures`] by a `TaskSim`, with no serve behind them.

use tole_desktop_model::task::MAX_OPEN_TASKS;
use tole_desktop_model::ShellState;

use super::fixtures::{failed, finished, hostile, long, noted, waiting, working, writing, Script};
use super::sim::TaskSim;
use crate::scenes::{model_of, Scene};

const BOARD: &str = "s3-task.png";

/// A window with `tasks` open, `shown` in the main area, and `edit` applied to
/// its model (a fold the owner opened, say).
fn page(
    name: &'static str,
    tasks: Vec<(String, TaskSim)>,
    shown: &str,
    edit: impl FnOnce(&mut crate::ShellModel),
) -> Scene {
    let mut model = model_of(ShellState::placeholder());
    model.task.preview(tasks, Some(shown));
    edit(&mut model);
    Scene {
        name,
        board: BOARD,
        model,
        focus: None,
    }
}

fn one(name: &'static str, sim: TaskSim) -> Scene {
    page(name, vec![("t-1".to_owned(), sim)], "t-1", |_| {})
}

/// The scenes of the task page.
pub fn scenes() -> Vec<Scene> {
    let three: Vec<(String, TaskSim)> = [finished(), working(), Script::new()]
        .into_iter()
        .take(MAX_OPEN_TASKS)
        .enumerate()
        .map(|(at, script)| (format!("t-{}", at + 1), script.sim(false)))
        .collect();
    let mut scenes = vec![
        one("task-working", working().sim(false)),
        one("task-writing", writing().sim(false)),
        one("task-done", finished().sim(false)),
        one("task-waiting-approval", waiting().sim(false)),
        one("task-note-while-working", noted().sim(false)),
        one("task-look-only", finished().sim(true)),
        one("task-empty", TaskSim::new(false)),
        one("task-opening", TaskSim::new(false).loading(true)),
        one("task-long", long(1_000).sim(false)),
        one("task-hostile", hostile().sim(false)),
        page(
            "task-failed-step-open",
            vec![("t-1".to_owned(), failed().sim(false))],
            "t-1",
            |m| {
                m.task.toggle_group("t-1", 1);
                m.task.toggle_technical("t-1", 1);
            },
        ),
        page("task-three-tabs", three, "t-2", |_| {}),
    ];
    scenes.extend(super::approval_scenes::scenes());
    scenes.extend(super::compose_scenes::scenes());
    scenes.extend(super::done_scenes::scenes());
    scenes.extend(super::panel_scenes::scenes());
    scenes
}
