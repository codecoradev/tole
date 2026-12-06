//! The keyboard order of a task's page: which controls exist and in which
//! order Tab visits them, as the model's rule so that a test can check what a
//! window really does against it (like `automations_stops` for the
//! Automations page).
//!
//! Top to bottom, as the page is drawn: the tabs of the open tasks (each tab,
//! then its close button), the button for another task, "Open Approvals" while
//! the task waits for an OK, Stop while a turn can be stopped, the controls of
//! the rows on screen (a "Working" group's fold, and its technical details
//! once it is open), "Jump to latest" while the owner is away from the end, the
//! composer, and the send button while there is something to send, then the
//! side panel: its toggle, its four tabs while it is open, and the search box
//! and sort button while the Files tab holds files. A control that is not on
//! screen is not a stop.

use super::panel::{PanelTab, PANEL_TABS};
use super::status::Phase;
use super::transcript::Item;
use super::view::TaskView;

/// A control of a task's page that can take keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskStop {
    /// The tab of the open task at this place of the open set.
    Tab(usize),
    /// The close button of that tab.
    CloseTab(usize),
    /// The button that starts another task.
    NewTab,
    /// The link to the Approvals page of a task that waits for an OK.
    OpenApprovals,
    Stop,
    /// The fold of the "Working" group at this row of the transcript.
    Group(usize),
    /// "Show technical details" of the open group at this row.
    Technical(usize),
    Jump,
    Composer,
    Send,
    /// The button that hides or shows the side panel.
    PanelToggle,
    /// A tab of the side panel.
    PanelTab(PanelTab),
    /// The Files search box.
    PanelSearch,
    /// The Files sort button.
    PanelSort,
}

/// What the order needs of the side panel (`TaskPanel::is_open`, `selected`,
/// `files_controls`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelShown {
    pub open: bool,
    pub controls: bool,
}

impl Default for PanelShown {
    /// The panel is open and has no controls: a fresh task.
    fn default() -> Self {
        PanelShown {
            open: true,
            controls: false,
        }
    }
}

/// What the order depends on.
#[derive(Debug, Clone, Copy)]
pub struct StopsOf<'a> {
    /// How many tasks are open (at most three).
    pub tabs: usize,
    pub view: &'a TaskView,
    /// "Jump to latest" is offered (`Pane::away`).
    pub away: bool,
    /// The composer's text could be sent now (`TaskView::can_send`).
    pub can_send: bool,
    pub panel: PanelShown,
}

/// The controls Tab visits on the page of a task, first to last.
pub fn task_stops(of: &StopsOf<'_>) -> Vec<TaskStop> {
    let mut stops = Vec::new();
    for at in 0..of.tabs {
        stops.push(TaskStop::Tab(at));
        stops.push(TaskStop::CloseTab(at));
    }
    stops.push(TaskStop::NewTab);
    let status = &of.view.status;
    if status.phase == Phase::WaitingApproval {
        stops.push(TaskStop::OpenApprovals);
    }
    if status.can_stop {
        stops.push(TaskStop::Stop);
    }
    for (i, item) in of.view.rows.iter().enumerate() {
        if let Item::Work(group) = item {
            let row = of.view.window.start + i;
            stops.push(TaskStop::Group(row));
            if group.expanded {
                stops.push(TaskStop::Technical(row));
            }
        }
    }
    if of.away {
        stops.push(TaskStop::Jump);
    }
    stops.push(TaskStop::Composer);
    if of.can_send {
        stops.push(TaskStop::Send);
    }
    // The panel is drawn beside the page: Tab reaches it after the composer.
    stops.push(TaskStop::PanelToggle);
    if of.panel.open {
        stops.extend(PANEL_TABS.iter().map(|t| TaskStop::PanelTab(*t)));
        if of.panel.controls {
            stops.extend([TaskStop::PanelSearch, TaskStop::PanelSort]);
        }
    }
    stops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{TaskEvent, TaskState, UserKind, Viewport};

    fn view_of(events: &[TaskEvent], open_first: bool) -> TaskView {
        let mut task = TaskState::new(false);
        for e in events {
            task.apply(e.clone());
        }
        if open_first {
            task.toggle_group(1);
        }
        let vp = Viewport {
            scroll_top: 0.0,
            height: 600.0,
            overscan: 0.0,
        };
        TaskView::of_state(&task, vp, 1)
    }

    fn working() -> Vec<TaskEvent> {
        vec![
            TaskEvent::UserMessage {
                seq: 1,
                text: "hi".into(),
                images: 0,
                kind: UserKind::Prompt,
            },
            TaskEvent::ToolIntent {
                seq: 2,
                id: "e1".into(),
                tool: "read_file".into(),
                target: None,
            },
            TaskEvent::Ready { busy: true },
        ]
    }

    #[test]
    fn the_page_is_visited_from_the_tabs_to_the_composer() {
        let view = view_of(&working(), false);
        let of = StopsOf {
            tabs: 2,
            view: &view,
            away: false,
            can_send: false,
            panel: PanelShown::default(),
        };
        assert_eq!(
            task_stops(&of),
            [
                TaskStop::Tab(0),
                TaskStop::CloseTab(0),
                TaskStop::Tab(1),
                TaskStop::CloseTab(1),
                TaskStop::NewTab,
                TaskStop::Stop,
                TaskStop::Group(1),
                TaskStop::Composer,
                TaskStop::PanelToggle,
                TaskStop::PanelTab(PanelTab::Files),
                TaskStop::PanelTab(PanelTab::Changes),
                TaskStop::PanelTab(PanelTab::History),
                TaskStop::PanelTab(PanelTab::Usage),
            ]
        );
    }

    #[test]
    fn the_panel_is_reached_after_the_composer_and_only_an_open_one_has_tabs_and_controls() {
        let view = view_of(&working(), false);
        let stops = |panel| {
            task_stops(&StopsOf {
                tabs: 1,
                view: &view,
                away: false,
                can_send: true,
                panel,
            })
        };
        let after = |panel| {
            let all = stops(panel);
            let at = all.iter().position(|s| *s == TaskStop::Send).unwrap();
            all[at + 1..].to_vec()
        };
        assert_eq!(
            after(PanelShown {
                open: true,
                controls: true
            }),
            [
                TaskStop::PanelToggle,
                TaskStop::PanelTab(PanelTab::Files),
                TaskStop::PanelTab(PanelTab::Changes),
                TaskStop::PanelTab(PanelTab::History),
                TaskStop::PanelTab(PanelTab::Usage),
                TaskStop::PanelSearch,
                TaskStop::PanelSort,
            ]
        );
        // Hidden: the toggle alone, so the owner can show it again.
        assert_eq!(
            after(PanelShown {
                open: false,
                controls: true
            }),
            [TaskStop::PanelToggle]
        );
    }

    #[test]
    fn an_open_group_adds_its_details_and_the_jump_and_send_appear_only_when_offered() {
        let view = view_of(&working(), true);
        let of = StopsOf {
            tabs: 1,
            view: &view,
            away: true,
            can_send: true,
            panel: PanelShown::default(),
        };
        let stops = task_stops(&of);
        let at = |s| stops.iter().position(|x| *x == s).expect("a stop");
        assert!(at(TaskStop::Group(1)) < at(TaskStop::Technical(1)));
        assert!(at(TaskStop::Technical(1)) < at(TaskStop::Jump));
        assert!(at(TaskStop::Jump) < at(TaskStop::Composer));
        assert!(at(TaskStop::Composer) < at(TaskStop::Send));
        assert!(
            at(TaskStop::Send) < at(TaskStop::PanelToggle),
            "the panel follows the page"
        );
    }

    #[test]
    fn stop_and_the_approvals_link_follow_what_the_model_says_the_owner_may_do() {
        let mut events = working();
        events.push(TaskEvent::ApprovalRequested(crate::task::ApprovalInfo {
            id: "a1".into(),
            tool: "write_file".into(),
            summary: None,
        }));
        let waiting = view_of(&events, false);
        let of = StopsOf {
            tabs: 1,
            view: &waiting,
            away: false,
            can_send: false,
            panel: PanelShown::default(),
        };
        let stops = task_stops(&of);
        assert!(stops.contains(&TaskStop::OpenApprovals));
        assert!(!stops.contains(&TaskStop::Stop), "the card answers it");
    }
}
