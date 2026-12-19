//! The key of every element of the Discussions page.
//!
//! A row, a helper and a round are keyed by their place in what the page
//! draws, never by an id or a name the serve gave: those are outside text, and
//! a key two elements share would send a press or the keyboard focus to the
//! wrong one. The press itself carries the exact id (see `host`).

use tole_desktop_model::discussions::{
    DiscussionStop, Group, HelperMode, BUDGET_CHOICES, ROUND_CHOICES,
};

use crate::model::ShellModel;

pub const PAGE: &str = "discussions-page";
pub const LIST: &str = "discussions-list";
pub const LIST_STATUS: &str = "discussions-list-status";
pub const ROWS: &str = "discussions-rows";
pub const NEW: &str = "discussions-new";
pub const REFRESH: &str = "discussions-refresh";
pub const PANE: &str = "discussions-pane";
pub const PANE_EMPTY: &str = "discussions-pane-empty";
pub const FORM: &str = "discussions-form";
pub const QUESTION: &str = "discussions-question";
pub const QUESTION_COUNT: &str = "discussions-question-count";
pub const CRITERIA: &str = "discussions-criteria";
/// The scroll viewport of each box (`auto_grow` keys it "scroll", which two
/// boxes on a page would share).
pub const QUESTION_SCROLL: &str = "discussions-question-scroll";
pub const CRITERIA_SCROLL: &str = "discussions-criteria-scroll";
pub const MODES: &str = "discussions-modes";
pub const HELPERS: &str = "discussions-helpers";
pub const HELPERS_STATUS: &str = "discussions-helpers-status";
pub const ROUNDS: &str = "discussions-rounds";
pub const BUDGETS: &str = "discussions-budgets";
pub const ESTIMATE: &str = "discussions-estimate";
pub const ESTIMATE_BOX: &str = "discussions-estimate-box";
pub const START: &str = "discussions-start";
pub const START_HINT: &str = "discussions-start-hint";
pub const REPORT: &str = "discussions-report";
pub const REPORT_STATUS: &str = "discussions-report-status";
pub const REPORT_NOTE: &str = "discussions-report-note";
pub const STOP: &str = "discussions-stop";
pub const RESUME: &str = "discussions-resume";
pub const ACTION_NOTE: &str = "discussions-action-note";
pub const QUESTION_TEXT: &str = "discussions-question-text";
pub const FOUND: &str = "discussions-found";
pub const CHECKED: &str = "discussions-checked";
pub const ROUND_LIST: &str = "discussions-round-list";
pub const SIDE: &str = "discussions-side";
pub const SIDE_HELPERS: &str = "discussions-side-helpers";

/// A line about the list (the page's own, in order).
pub fn list_note(at: usize) -> String {
    format!("discussions-list-note-{at}")
}

/// The heading of the group at `at` (only groups with rows are drawn).
pub fn group(at: usize) -> String {
    format!("discussions-group-{at}")
}

/// The row at `at` of the list, counted through the groups as drawn.
pub fn row(at: usize) -> String {
    format!("discussions-row-{at}")
}

/// A card of the helpers' choice: 0 is "I choose", 1 is "Let Tole choose".
pub fn mode(at: usize) -> String {
    format!("discussions-mode-{at}")
}

/// The helper at `at` of the helpers listed.
pub fn helper(at: usize) -> String {
    format!("discussions-helper-{at}")
}

/// The choice of rounds at `at` of [`ROUND_CHOICES`].
pub fn rounds(at: usize) -> String {
    format!("discussions-rounds-{at}")
}

/// The choice of token limit at `at` of [`BUDGET_CHOICES`].
pub fn budget(at: usize) -> String {
    format!("discussions-budget-{at}")
}

/// A line the form says about the cost check, the start or the last press.
pub fn form_note(at: usize) -> String {
    format!("discussions-form-note-{at}")
}

/// A line of the estimate (its plan, its advice, its limits).
pub fn estimate_line(at: usize) -> String {
    format!("discussions-estimate-line-{at}")
}

/// The round at `at` of the report.
pub fn round(at: usize) -> String {
    format!("discussions-round-{at}")
}

/// A criterion of the list at `at`.
pub fn criterion(at: usize) -> String {
    format!("discussions-criterion-{at}")
}

/// A helper named at the side of the report, at `at`.
pub fn side_helper(at: usize) -> String {
    format!("discussions-side-helper-{at}")
}

/// The place of the row `id` in the list as drawn: through the groups in
/// their order, as the model's Tab order visits them.
pub fn row_place(
    m: &ShellModel,
    id: &tole_desktop_model::discussions::DiscussionId,
) -> Option<usize> {
    let list = &m.discussions.page.view.list;
    Group::ALL
        .iter()
        .flat_map(|g| list.rows_in(*g))
        .position(|r| r.id == *id)
}

/// The key of a stop of the page, from where its row or helper stands in the
/// model's lists; `None` for a stop that is not in them.
pub fn stop(stop: &DiscussionStop, m: &ShellModel) -> Option<String> {
    let page = &m.discussions.page;
    Some(match stop {
        DiscussionStop::New => NEW.to_owned(),
        DiscussionStop::Refresh => REFRESH.to_owned(),
        DiscussionStop::Row(id) => row(row_place(m, id)?),
        DiscussionStop::Question => QUESTION.to_owned(),
        DiscussionStop::Criteria => CRITERIA.to_owned(),
        DiscussionStop::Mode(HelperMode::Owner) => mode(0),
        DiscussionStop::Mode(HelperMode::Tole) => mode(1),
        DiscussionStop::Helper(name) => helper(
            page.view
                .helpers
                .helpers
                .iter()
                .position(|h| h.name == *name)?,
        ),
        DiscussionStop::Rounds(n) => rounds(ROUND_CHOICES.iter().position(|c| c == n)?),
        DiscussionStop::Budget(n) => budget(BUDGET_CHOICES.iter().position(|c| c == n)?),
        DiscussionStop::Estimate => ESTIMATE.to_owned(),
        DiscussionStop::Start => START.to_owned(),
        DiscussionStop::Stop => STOP.to_owned(),
        DiscussionStop::Resume => RESUME.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_of_the_same_kind_never_collide() {
        let mut keys: Vec<String> = [
            PAGE,
            LIST,
            LIST_STATUS,
            ROWS,
            NEW,
            REFRESH,
            PANE,
            PANE_EMPTY,
            FORM,
            QUESTION,
            QUESTION_COUNT,
            CRITERIA,
            QUESTION_SCROLL,
            CRITERIA_SCROLL,
            MODES,
            HELPERS,
            HELPERS_STATUS,
            ROUNDS,
            BUDGETS,
            ESTIMATE,
            ESTIMATE_BOX,
            START,
            START_HINT,
            REPORT,
            REPORT_STATUS,
            REPORT_NOTE,
            STOP,
            RESUME,
            ACTION_NOTE,
            QUESTION_TEXT,
            FOUND,
            CHECKED,
            ROUND_LIST,
            SIDE,
            SIDE_HELPERS,
        ]
        .map(str::to_owned)
        .to_vec();
        for at in 0..3 {
            keys.extend([
                list_note(at),
                group(at),
                row(at),
                mode(at),
                helper(at),
                rounds(at),
                budget(at),
                form_note(at),
                estimate_line(at),
                round(at),
                criterion(at),
                side_helper(at),
            ]);
        }
        let unique: HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
    }
}
