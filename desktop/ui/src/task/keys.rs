//! The key of every element of the task page. Like the shell's keys they hold
//! no word: they are built from the model's handles (a session id, a row, a
//! place among the open tasks). A session id comes from the serve and is never
//! shown; it only keeps the elements of one task apart from another's, so the
//! scroll and the focus of a task are its own.

use tole_desktop_model::task::TaskStop;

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
    }
}
