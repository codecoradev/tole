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
//! card of a request that waits for an OK (the two answers while it can be
//! answered, then its technical details, then the link to the Approvals page:
//! the details come after the answers so that Shift+Tab from nothing never
//! lands on one), the remove button of each image in the tray, the composer, and
//! the send button while there is something to send, then the side panel: its
//! toggle, its four tabs while it is open, the Files tab's "Open the folder"
//! while that tab is selected and the task's folder is known, and the search
//! box and sort button while the Files tab holds files. The Done card of a
//! finished task sits with the request card above the composer: its "Open the
//! folder" while the folder is known, then its technical details. A control that is not on screen is not a
//! stop; the paperclip and the care label are drawn disabled (see `care` and
//! `tray`) and are not stops.

use super::approval::CardStops;
use super::composer::{Attachment, AttachmentId};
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
    /// "Don't allow" of the card the task shows.
    CardDontAllow,
    /// "Allow once" of the card the task shows.
    CardAllowOnce,
    /// "Show technical details" of that card.
    CardDetails,
    /// The link from that card to its place on the Approvals page.
    CardOpenInApprovals,
    /// The button that takes this image out of the tray.
    RemoveImage(AttachmentId),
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
    /// "Open the folder" of the Files tab.
    PanelOpenFolder,
    /// "Open the folder" of the Done card.
    DoneOpenFolder,
    /// "Show technical details" of the Done card.
    DoneDetails,
}

/// What the order needs of the side panel (`TaskPanel::is_open`, `selected`,
/// `files_controls`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelShown {
    pub open: bool,
    pub controls: bool,
    /// The Files tab is selected and the task's folder is known: its "Open the
    /// folder" button is drawn, before the search box.
    pub folder: bool,
}

/// What the order needs of the Done card (`TaskDone::of` is `Some`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoneStops {
    /// The task's folder is known: "Open the folder" is drawn.
    pub folder: bool,
    /// "Show technical details" is drawn (`TaskDone::has_details`).
    pub details: bool,
}

impl Default for PanelShown {
    /// The panel is open and has no controls: a fresh task.
    fn default() -> Self {
        PanelShown {
            open: true,
            controls: false,
            folder: false,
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
    /// The card the task shows, when a request of it waits.
    pub card: Option<CardStops>,
    /// The images in the tray of the message being written.
    pub images: &'a [Attachment],
    pub panel: PanelShown,
    /// The Done card the task shows, when it is over.
    pub done: Option<DoneStops>,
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
    if let Some(card) = of.card {
        if card.answerable {
            stops.push(TaskStop::CardDontAllow);
            stops.push(TaskStop::CardAllowOnce);
        }
        stops.push(TaskStop::CardDetails);
        stops.push(TaskStop::CardOpenInApprovals);
    }
    // The Done card sits with the request card, above the composer: the folder
    // button, then its technical details, so that Shift+Tab from nothing never
    // lands on the details.
    if let Some(done) = of.done {
        if done.folder {
            stops.push(TaskStop::DoneOpenFolder);
        }
        if done.details {
            stops.push(TaskStop::DoneDetails);
        }
    }
    stops.extend(of.images.iter().map(|a| TaskStop::RemoveImage(a.id)));
    stops.push(TaskStop::Composer);
    if of.can_send {
        stops.push(TaskStop::Send);
    }
    // The panel is drawn beside the page: Tab reaches it after the composer.
    stops.push(TaskStop::PanelToggle);
    if of.panel.open {
        stops.extend(PANEL_TABS.iter().map(|t| TaskStop::PanelTab(*t)));
        if of.panel.folder {
            stops.push(TaskStop::PanelOpenFolder);
        }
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
            card: None,
            images: &[],
            done: None,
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
                card: None,
                images: &[],
                done: None,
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
                controls: true,
                folder: false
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
                controls: true,
                folder: false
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
            card: None,
            images: &[],
            done: None,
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
            card: None,
            images: &[],
            done: None,
            panel: PanelShown::default(),
        };
        let stops = task_stops(&of);
        assert!(stops.contains(&TaskStop::OpenApprovals));
        assert!(!stops.contains(&TaskStop::Stop), "the card answers it");
    }

    #[test]
    fn the_card_of_a_waiting_request_sits_between_the_list_and_the_composer() {
        let view = view_of(&working(), true);
        let with = |answerable| {
            task_stops(&StopsOf {
                tabs: 1,
                view: &view,
                away: true,
                can_send: true,
                card: Some(CardStops { answerable }),
                images: &[],
                done: None,
                panel: PanelShown::default(),
            })
        };
        let stops = with(true);
        let at = |s| stops.iter().position(|x| *x == s).expect("a stop");
        assert!(at(TaskStop::Jump) < at(TaskStop::CardDontAllow));
        assert_eq!(at(TaskStop::CardDontAllow) + 1, at(TaskStop::CardAllowOnce));
        assert!(at(TaskStop::CardAllowOnce) < at(TaskStop::CardDetails));
        assert!(at(TaskStop::CardDetails) < at(TaskStop::CardOpenInApprovals));
        assert!(at(TaskStop::CardOpenInApprovals) < at(TaskStop::Composer));
        // No button to reach once the card cannot be answered; the links stay.
        let done = with(false);
        assert!(!done.contains(&TaskStop::CardAllowOnce));
        assert!(!done.contains(&TaskStop::CardDontAllow));
        assert!(
            done.contains(&TaskStop::CardDetails) && done.contains(&TaskStop::CardOpenInApprovals)
        );
    }

    #[test]
    fn the_done_card_has_its_folder_button_then_its_details_before_the_composer() {
        let view = view_of(&working(), false);
        let with = |done, folder| {
            task_stops(&StopsOf {
                tabs: 1,
                view: &view,
                away: false,
                can_send: true,
                card: None,
                images: &[],
                done,
                panel: PanelShown {
                    open: true,
                    controls: true,
                    folder,
                },
            })
        };
        let both = with(
            Some(DoneStops {
                folder: true,
                details: true,
            }),
            true,
        );
        let at = |s| both.iter().position(|x| *x == s).expect("a stop");
        assert_eq!(at(TaskStop::DoneOpenFolder) + 1, at(TaskStop::DoneDetails));
        assert!(at(TaskStop::DoneDetails) < at(TaskStop::Composer));
        // The panel's button comes after the tabs and before the search.
        assert!(at(TaskStop::PanelTab(PANEL_TABS[3])) < at(TaskStop::PanelOpenFolder));
        assert!(at(TaskStop::PanelOpenFolder) < at(TaskStop::PanelSearch));
        // A task with no folder has no button; one with nothing technical no link.
        let none = with(
            Some(DoneStops {
                folder: false,
                details: false,
            }),
            false,
        );
        for s in [
            TaskStop::DoneOpenFolder,
            TaskStop::DoneDetails,
            TaskStop::PanelOpenFolder,
        ] {
            assert!(!none.contains(&s), "{s:?}");
        }
        assert!(!with(None, false).contains(&TaskStop::DoneOpenFolder));
    }

    #[test]
    fn each_image_of_the_tray_has_a_remove_button_before_the_composer() {
        use crate::task::Tray;
        let view = view_of(&working(), false);
        let mut tray = Tray::default();
        let a = tray.attach("a.png", 5).unwrap();
        let b = tray.attach("b.png", 5).unwrap();
        let stops = task_stops(&StopsOf {
            tabs: 1,
            view: &view,
            away: false,
            can_send: false,
            card: None,
            images: tray.items(),
            done: None,
            panel: PanelShown::default(),
        });
        let at = stops
            .iter()
            .position(|s| *s == TaskStop::RemoveImage(a))
            .expect("the first image");
        assert_eq!(
            stops[at..at + 3],
            [
                TaskStop::RemoveImage(a),
                TaskStop::RemoveImage(b),
                TaskStop::Composer
            ]
        );
    }
}
