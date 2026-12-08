//! The scenes of the side panel (board S3, right side): each tab in each of
//! its states, with no serve behind them. The rows are sample data; the words,
//! states and bounds are the model's.

use tole_desktop_model::task::{PanelFile, PanelTab, PanelUsage};
use tole_desktop_model::ShellState;

use super::fixtures::{
    edited, finished, hostile_files, hostile_panel, long, only_read, panel_files, panel_usage,
    ran_programs, unnamed_panel, working, FAILED_READ, NOT_CONNECTED,
};
use super::sim::TaskSim;
use crate::scenes::{model_of, Scene};

const BOARD: &str = "s3-task.png";

/// One task `t-1` shown, with `edit` applied to its panel and its model.
fn scene(
    name: &'static str,
    sim: TaskSim,
    tab: PanelTab,
    edit: impl FnOnce(&mut crate::ShellModel),
) -> Scene {
    let mut model = model_of(ShellState::placeholder());
    model
        .task
        .preview(vec![("t-1".to_owned(), sim)], Some("t-1"));
    model.task.select_panel_tab("t-1", tab);
    edit(&mut model);
    Scene {
        name,
        board: BOARD,
        model,
        focus: None,
    }
}

fn panel_of(m: &mut crate::ShellModel) -> &mut tole_desktop_model::task::TaskPanel {
    m.task.panel_mut("t-1").expect("panel")
}

/// The scenes of the panel.
pub fn scenes() -> Vec<Scene> {
    let files_sim = || finished().sim(false).with_files(panel_files());
    vec![
        scene("task-panel-files", files_sim(), PanelTab::Files, |_| {}),
        scene(
            "task-panel-files-searched",
            files_sim(),
            PanelTab::Files,
            |m| {
                panel_of(m).set_files_search("invoice-0");
                m.task.panel_search_mut("t-1").replace_text("invoice-0");
            },
        ),
        scene(
            "task-panel-files-no-match",
            files_sim(),
            PanelTab::Files,
            |m| {
                panel_of(m).set_files_search("zzz");
                m.task.panel_search_mut("t-1").replace_text("zzz");
            },
        ),
        scene(
            "task-panel-files-by-path",
            files_sim(),
            PanelTab::Files,
            |m| m.task.cycle_panel_sort("t-1"),
        ),
        scene(
            "task-panel-files-empty",
            finished().sim(false),
            PanelTab::Files,
            |_| {},
        ),
        // A serve that says it has nothing for the tab (the model keeps the
        // state for it; the live feed no longer asks for it).
        scene(
            "task-panel-files-unavailable",
            finished().sim(false),
            PanelTab::Files,
            |m| panel_of(m).set_unavailable(PanelTab::Files),
        ),
        scene(
            "task-panel-files-cut",
            finished().sim(false).with_files(
                (0..tole_desktop_model::task::MAX_FILE_ROWS + 10)
                    .map(|n| PanelFile {
                        path: format!("file-{n:05}.md"),
                        bytes: Some(n as u64),
                        time_ms: Some(n as u64),
                        action: None,
                    })
                    .collect(),
            ),
            PanelTab::Files,
            |_| {},
        ),
        scene(
            "task-panel-changes",
            edited().sim(false),
            PanelTab::Changes,
            |_| {},
        ),
        scene(
            "task-panel-changes-programs-only",
            ran_programs().sim(false),
            PanelTab::Changes,
            |_| {},
        ),
        scene(
            "task-panel-changes-empty",
            only_read().sim(false),
            PanelTab::Changes,
            |_| {},
        ),
        scene(
            "task-panel-changes-reading",
            TaskSim::new(false).loading(true),
            PanelTab::Changes,
            |_| {},
        ),
        scene(
            "task-panel-changes-partial",
            edited().sim(false).incomplete(),
            PanelTab::Changes,
            |_| {},
        ),
        scene(
            "task-panel-changes-stale",
            edited().sim(false),
            PanelTab::Changes,
            |m| panel_of(m).changes_failed(FAILED_READ),
        ),
        scene(
            "task-panel-history",
            edited().sim(false),
            PanelTab::History,
            |_| {},
        ),
        scene(
            "task-panel-history-empty",
            TaskSim::new(false),
            PanelTab::History,
            |_| {},
        ),
        scene(
            "task-panel-history-cut",
            long(300).sim(false),
            PanelTab::History,
            |_| {},
        ),
        scene(
            "task-panel-usage",
            working().sim(false).with_usage(panel_usage()),
            PanelTab::Usage,
            |_| {},
        ),
        scene(
            "task-panel-usage-partly-reported",
            working().sim(false).with_usage(PanelUsage {
                prompt_tokens: Some(900),
                ..PanelUsage::default()
            }),
            PanelTab::Usage,
            |_| {},
        ),
        scene(
            "task-panel-usage-unknown",
            working().sim(false),
            PanelTab::Usage,
            |_| {},
        ),
        scene(
            "task-panel-usage-failed",
            working().sim(false),
            PanelTab::Usage,
            |m| panel_of(m).usage_failed(NOT_CONNECTED),
        ),
        scene(
            "task-panel-hidden",
            finished().sim(false),
            PanelTab::Files,
            |m| m.task.toggle_panel("t-1"),
        ),
        scene(
            "task-panel-hostile-changes",
            hostile_panel().sim(false),
            PanelTab::Changes,
            |_| {},
        ),
        scene(
            "task-panel-hostile-history",
            hostile_panel().sim(false),
            PanelTab::History,
            |_| {},
        ),
        scene(
            "task-panel-unnamed-changes",
            unnamed_panel().sim(false),
            PanelTab::Changes,
            |_| {},
        ),
        scene(
            "task-panel-unnamed-history",
            unnamed_panel().sim(false),
            PanelTab::History,
            |_| {},
        ),
        scene(
            "task-panel-hostile-files",
            finished().sim(false).with_files(hostile_files()),
            PanelTab::Files,
            |_| {},
        ),
    ]
}
