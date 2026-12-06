//! The key of every element of the task page. Like the shell's keys they hold
//! no word: they are built from the model's handles (a session id, a row, a
//! place among the open tasks). A session id comes from the serve and is never
//! shown; it only keeps the elements of one task apart from another's, so the
//! scroll and the focus of a task are its own.

use tole_desktop_model::task::{PanelTab, TaskStop};

pub const STRIP: &str = "task-strip";
pub const STATUS: &str = "task-status";
pub const CHIP: &str = "task-look-only";
pub const NEW_TAB: &str = "task-new-tab";
pub const OPEN_APPROVALS: &str = "task-open-approvals";
pub const STOP: &str = "task-stop";
pub const JUMP: &str = "task-jump";
pub const NOTE: &str = "task-note";
pub const EMPTY: &str = "task-empty";
pub const MARK: &str = "task-mark";
pub const FULL: &str = "task-full";
pub const COMPOSER_NOTE: &str = "task-composer-note";
pub const COMPOSER_KEYS: &str = "task-composer-keys";

/// The side panel and the controls of its head and of the Files tab.
pub const PANEL: &str = "task-panel";
pub const PANEL_TABS: &str = "task-panel-tabs";
pub const PANEL_TOGGLE: &str = "task-panel-toggle";
pub const PANEL_BODY: &str = "task-panel-body";
pub const PANEL_STATE: &str = "task-panel-state";
pub const PANEL_STALE: &str = "task-panel-stale";
pub const PANEL_PARTIAL: &str = "task-panel-partial";
pub const PANEL_SUMMARY: &str = "task-panel-summary";
pub const PANEL_NOTE: &str = "task-panel-note";
pub const PANEL_SEARCH: &str = "task-panel-search";
pub const PANEL_SEARCH_INPUT: &str = "task-panel-search-input";
pub const PANEL_SORT: &str = "task-panel-sort";

/// A tab of the panel.
pub fn panel_tab(tab: PanelTab) -> String {
    format!(
        "task-panel-tab-{}",
        match tab {
            PanelTab::Files => "files",
            PanelTab::Changes => "changes",
            PanelTab::History => "history",
            PanelTab::Usage => "usage",
        }
    )
}

/// A row of the panel's list, by its place in the list (never by its words,
/// which come from files and models), and its two cells.
pub fn panel_row(at: usize) -> String {
    format!("task-panel-row-{at}")
}

pub fn panel_row_name(at: usize) -> String {
    format!("task-panel-row-name-{at}")
}

pub fn panel_row_tag(at: usize) -> String {
    format!("task-panel-row-tag-{at}")
}

/// A line of the Usage tab, by its place.
pub fn panel_usage(at: usize) -> String {
    format!("task-panel-usage-{at}")
}

/// The page of a task.
pub fn page(id: &str) -> String {
    format!("task-page-{id}")
}

/// The scrolling list of a task.
pub fn transcript(id: &str) -> String {
    format!("task-transcript-{id}")
}

/// The column inside the list, which holds the padding and the rows.
pub fn content(id: &str) -> String {
    format!("task-content-{id}")
}

/// The composer's box and its text input.
pub fn composer(id: &str) -> String {
    format!("task-composer-{id}")
}

pub fn composer_input(id: &str) -> String {
    format!("task-composer-input-{id}")
}

pub fn send(id: &str) -> String {
    format!("task-send-{id}")
}

/// The tab at this place of the open tasks, and its close button.
pub fn tab(at: usize) -> String {
    format!("task-tab-{at}")
}

pub fn close_tab(at: usize) -> String {
    format!("task-close-tab-{at}")
}

/// A row of the transcript.
pub fn row(row: usize) -> String {
    format!("task-row-{row}")
}

/// The fold of the "Working" group at a row, and its technical details link.
pub fn group(row: usize) -> String {
    format!("task-group-{row}")
}

pub fn technical(row: usize) -> String {
    format!("task-technical-{row}")
}

/// The list of the steps of the "Working" group at a row.
pub fn steps(row: usize) -> String {
    format!("task-steps-{row}")
}

/// A step of the "Working" group at a row, its dot, how it stands and its
/// technical line.
pub fn step(row: usize, at: usize) -> String {
    format!("task-step-{row}-{at}")
}

pub fn step_dot(row: usize, at: usize) -> String {
    format!("task-step-dot-{row}-{at}")
}

pub fn step_state(row: usize, at: usize) -> String {
    format!("task-step-state-{row}-{at}")
}

pub fn step_tech(row: usize, at: usize) -> String {
    format!("task-step-tech-{row}-{at}")
}

/// The words of a row, in its bubble (the owner's) or as they stand.
pub fn words(row: usize) -> String {
    format!("task-words-{row}")
}

/// The element key of a stop of the task `id`.
pub fn of_stop(stop: TaskStop, id: &str) -> String {
    match stop {
        TaskStop::Tab(at) => tab(at),
        TaskStop::CloseTab(at) => close_tab(at),
        TaskStop::NewTab => NEW_TAB.to_owned(),
        TaskStop::OpenApprovals => OPEN_APPROVALS.to_owned(),
        TaskStop::Stop => STOP.to_owned(),
        TaskStop::Group(r) => group(r),
        TaskStop::Technical(r) => technical(r),
        TaskStop::Jump => JUMP.to_owned(),
        TaskStop::Composer => composer_input(id),
        TaskStop::Send => send(id),
        TaskStop::PanelToggle => PANEL_TOGGLE.to_owned(),
        TaskStop::PanelTab(tab) => panel_tab(tab),
        TaskStop::PanelSearch => PANEL_SEARCH_INPUT.to_owned(),
        TaskStop::PanelSort => PANEL_SORT.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_has_its_own_elements_and_the_rows_of_one_kind_never_collide() {
        assert_ne!(transcript("a"), transcript("b"));
        assert_ne!(composer_input("a"), composer("a"));
        assert_ne!(group(3), technical(3));
        assert_ne!(tab(1), close_tab(1));
        assert_ne!(row(1), group(1));
        assert_eq!(of_stop(TaskStop::Composer, "a"), composer_input("a"));
        assert_eq!(of_stop(TaskStop::Group(4), "a"), group(4));
        let tabs: Vec<_> = tole_desktop_model::task::PANEL_TABS
            .iter()
            .map(|t| panel_tab(*t))
            .collect();
        for (i, a) in tabs.iter().enumerate() {
            assert!(tabs[i + 1..].iter().all(|b| a != b), "{tabs:?}");
        }
        assert_ne!(panel_row(1), panel_row_name(1));
        assert_eq!(of_stop(TaskStop::PanelTab(PanelTab::Usage), "a"), tabs[3]);
    }
}
