//! Sample task rows for a window with no serve behind it.
//!
//! The model groups and filters whatever rows it is given
//! (`ShellState::task_groups`); this module only makes the rows: a few made-up
//! tasks per sample folder and one quick chat, with one waiting for an OK, one
//! working and one with a new-reply count. They are data, never a rule: the
//! status, the kind, the counts and the times all come out of the model.

use tole_desktop_model::{RawTaskRow, ShellState, TaskGroup};

use crate::model::ShellModel;

/// The clock the sample times are made from (a fixed instant, so a render is
/// the same every time).
pub const SAMPLE_NOW_MS: u64 = 1_700_000_000_000;

const MINUTE_MS: u64 = 60_000;

/// The sample rows of `state`'s folders, newest first inside a folder, plus the
/// ids the approvals queue would name (the first row of the first folder).
pub fn sample_rows(state: &ShellState) -> (Vec<RawTaskRow>, Vec<String>) {
    let mut rows = Vec::new();
    for (at, folder) in state.folders.iter().take(2).enumerate() {
        for (n, (name, preview)) in [
            ("Sort the invoices", "Read 12 files in inbox/7"),
            ("Draft the reply", "Waiting for the letter's date"),
        ]
        .into_iter()
        .enumerate()
        {
            let step = u64::try_from(at * 2 + n).unwrap_or(0);
            rows.push(RawTaskRow {
                id: format!("sample-{}-{n}", folder.id.0),
                name: Some(name.to_owned()),
                folder: folder.path.clone(),
                last_activity_ms: Some(SAMPLE_NOW_MS - (step + 1) * 7 * MINUTE_MS),
                live: n == 0,
                busy: n == 0,
                started: true,
                preview: Some(preview.to_owned()),
                new_replies: (n == 1).then_some(2),
            });
        }
    }
    rows.push(RawTaskRow {
        id: "sample-quick-0".to_owned(),
        name: None,
        folder: String::new(),
        last_activity_ms: Some(SAMPLE_NOW_MS - 3 * 24 * 60 * MINUTE_MS),
        started: true,
        ..RawTaskRow::default()
    });
    let waiting = rows.first().map(|r| vec![r.id.clone()]).unwrap_or_default();
    (rows, waiting)
}

/// The sample groups of `state`, as the model builds them.
pub fn sample_groups(state: &ShellState) -> Vec<TaskGroup> {
    let (rows, waiting) = sample_rows(state);
    state.task_groups(&rows, &waiting)
}

/// A shell showing `state` with the sample rows and the sample clock.
pub fn sampled(state: ShellState) -> ShellModel {
    let mut shell = ShellModel::new(state);
    shell.groups = Some(sample_groups(&shell.state));
    shell.now_ms = SAMPLE_NOW_MS;
    shell
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::task::Phase;
    use tole_desktop_model::TaskGroupKey;

    #[test]
    fn the_sample_groups_are_the_models_grouping_of_the_sample_rows() {
        let state = ShellState::placeholder();
        let groups = sample_groups(&state);
        assert_eq!(groups.len(), state.folders.len() + 1);
        assert_eq!(groups.last().map(|g| g.key), Some(TaskGroupKey::QuickChats));
        let waiting: Vec<_> = groups
            .iter()
            .flat_map(|g| &g.rows)
            .filter(|r| r.phase() == Phase::WaitingApproval)
            .collect();
        assert_eq!(waiting.len(), 1);
    }
}
