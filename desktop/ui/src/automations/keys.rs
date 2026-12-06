//! The key of every element of the Automations page.
//!
//! A row, a switch and a run are keyed by their place in the list the page
//! draws, never by the id the serve gave: an id is any text (control
//! characters, bidirectional marks, two ids that look the same once cleaned),
//! and a key that two elements share would send a press or the keyboard focus
//! to the wrong one. The press itself carries the exact id (see `host`).

use tole_desktop_model::AutomationsStop;

use crate::model::ShellModel;

pub const PAGE: &str = "automations-page";
pub const COUNT: &str = "automations-count";
pub const TABLE: &str = "automations-table";
pub const HEAD: &str = "automations-head";
pub const STAND_IN: &str = "automations-stand-in";
pub const DISMISS: &str = "automations-dismiss";
pub const SCHEDULER: &str = "automations-scheduler";
pub const HISTORY: &str = "automations-history";
pub const HISTORY_TEXT: &str = "automations-history-text";
pub const RUNS: &str = "automations-runs";

/// The row of the table at `at` (0 is the first), the button that picks it.
pub fn row(at: usize) -> String {
    format!("automations-row-{at}")
}

/// The line of the table that holds the row at `at`, its button and its switch.
pub fn line(at: usize) -> String {
    format!("automations-line-{at}")
}

/// The name cell of the row at `at`, the one that takes what is left.
pub fn name(at: usize) -> String {
    format!("automations-name-{at}")
}

/// The last-result cell of the row at `at`, the last column of its button.
pub fn last(at: usize) -> String {
    format!("automations-last-{at}")
}

/// The switch of the row at `at`.
pub fn switch(at: usize) -> String {
    format!("automations-switch-{at}")
}

/// A notice under the table (the page's own come first, then the switch's).
pub fn notice(at: usize) -> String {
    format!("automations-notice-{at}")
}

/// A line under the runs.
pub fn history_notice(at: usize) -> String {
    format!("automations-history-notice-{at}")
}

/// The run at `at` of the history (newest first, as the serve sends them).
pub fn run(at: usize) -> String {
    format!("automations-run-{at}")
}

/// "Open in Approvals" of the run at `at`.
pub fn open(at: usize) -> String {
    format!("automations-open-{at}")
}

/// The key of a stop of the page, from where its row or run stands in the
/// model's lists; `None` for a stop that is not in them.
pub fn stop(stop: &AutomationsStop, m: &ShellModel) -> Option<String> {
    let page = &m.automations.page;
    Some(match stop {
        AutomationsStop::Row(id) => row(page.rows.iter().position(|r| r.id == *id)?),
        AutomationsStop::Switch(id) => switch(page.rows.iter().position(|r| r.id == *id)?),
        AutomationsStop::DismissNotice => DISMISS.to_owned(),
        AutomationsStop::OpenInApprovals(fire) => {
            open(page.history.iter().position(|e| e.fire_id == *fire)?)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_of_the_same_kind_never_collide() {
        let mut keys = vec![
            PAGE,
            COUNT,
            TABLE,
            HEAD,
            STAND_IN,
            DISMISS,
            SCHEDULER,
            HISTORY,
            HISTORY_TEXT,
            RUNS,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
        for at in 0..3 {
            keys.extend([
                row(at),
                line(at),
                name(at),
                last(at),
                switch(at),
                notice(at),
                history_notice(at),
                run(at),
                open(at),
            ]);
        }
        let unique: HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
    }
}
