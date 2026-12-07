//! The key of every element of the Approvals page and of the approval card.
//!
//! Built from the model's own handles (a request id, a button, a tab) and
//! holding no word. A request id passed the model's id check on the way in
//! (`ApprovalsState` refuses any other), so it is safe in a key. Every key of
//! a card carries the id of THAT card: a press that began on one card cannot
//! finish on another.

use tole_desktop_model::approvals::{Button, PageStop, Tab, BUTTONS};

use crate::model::ShellModel;

pub const PAGE: &str = "approvals-page";
pub const BAR: &str = "approvals-bar";
pub const LIST: &str = "approvals-list";
pub const TABS: &str = "approvals-tabs";
pub const ROWS: &str = "approvals-rows";
pub const EMPTY: &str = "approvals-empty";
pub const DETAIL: &str = "approvals-detail";
pub const NO_CARD: &str = "approvals-no-card";
pub const REFUSED: &str = "approvals-refused";
pub const PREVIEW: &str = "approvals-preview";

/// A tab of the list.
pub fn tab(tab: Tab) -> &'static str {
    match tab {
        Tab::Waiting => "approvals-tab-waiting",
        Tab::Decided => "approvals-tab-decided",
    }
}

/// A row of the list.
pub fn row(id: &str) -> String {
    format!("approvals-row-{id}")
}

/// The card of a request.
pub fn card(id: &str) -> String {
    format!("approvals-card-{id}")
}

/// An answer of the card, by its place in the model's `BUTTONS`.
pub fn answer(id: &str, button: Button) -> String {
    let at = BUTTONS.iter().position(|b| *b == button).unwrap_or(0);
    format!("approvals-answer-{id}-{at}")
}

/// "Show technical details" of the card.
pub fn details(id: &str) -> String {
    format!("approvals-details-{id}")
}

/// The link of a card to its task.
pub fn open_task(id: &str) -> String {
    format!("approvals-open-task-{id}")
}

/// The line under that link when the task could not be opened.
pub fn open_task_problem(id: &str) -> String {
    format!("approvals-open-task-problem-{id}")
}

/// A line above the list about what it cannot be trusted for.
pub fn notice(at: usize) -> String {
    format!("approvals-notice-{at}")
}

/// The key of a stop of the page, as the views set it. The card's own stops
/// belong to the card that is selected (the model lists them only then).
pub fn of_stop(stop: &PageStop, m: &ShellModel) -> Option<String> {
    let card = || m.approvals.queue.selected();
    Some(match stop {
        PageStop::TabWaiting => tab(Tab::Waiting).to_owned(),
        PageStop::TabDecided => tab(Tab::Decided).to_owned(),
        PageStop::Row(id) => row(id),
        PageStop::Details => details(card()?),
        PageStop::OpenTask => open_task(card()?),
        PageStop::DontAllow => answer(card()?, Button::DontAllow),
        PageStop::AllowOnce => answer(card()?, Button::AllowOnce),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_keys_of_one_card_never_collide() {
        let keys = [
            card("a"),
            details("a"),
            open_task("a"),
            open_task_problem("a"),
            answer("a", Button::DontAllow),
            answer("a", Button::AllowOnce),
            row("a"),
            tab(Tab::Waiting).to_owned(),
            tab(Tab::Decided).to_owned(),
            notice(0),
            notice(1),
        ];
        let unique: HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
    }

    #[test]
    fn a_key_of_a_card_names_its_request() {
        assert!(answer("apr-1", Button::AllowOnce).contains("apr-1"));
        assert_ne!(
            answer("apr-1", Button::AllowOnce),
            answer("apr-2", Button::AllowOnce)
        );
    }
}
