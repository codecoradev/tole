//! What a window reads of one open task: a plain-data value, with no toolkit
//! and no driver in it.
//!
//! The GPUI window reads the driver's own `TaskView` (`tole-desktop`, which a
//! Rune crate cannot depend on). [`TaskView`] is its mirror in the model: the
//! driver's fields, except three that only the driver's approval answers use:
//! `deciding` (the answers queued or on their way), `undecidable` (the
//! approvals that can only be answered elsewhere) and `approvals_stale` (the
//! queue was lost with the stream). A window that has only the model draws the
//! approvals as the driver lists them and cannot mark one as busy, stuck or
//! possibly out of date. The driver's host converts one into the other.
//! The part that is a rule, not a fact about a serve, is built here from the
//! model's own [`TaskState`] ([`TaskView::of_state`]): the status row, the
//! window of rows and their padding, the groups that are going on, the name of
//! the tab.
//!
//! [`TaskView::empty`], for a task nothing is known of yet, has its link
//! `Connecting` while its status row is the one of a new task, whose send mode
//! is `SendMode::Send`: Enter is offered before any driver exists. That call
//! has nobody to take it; the host refuses it, and the page then gives the
//! words back with the note that says so (`TaskPage::call_refused`).

use super::composer::Composer;
use super::event::ApprovalInfo;
use super::panel_feed::PanelFeed;
use super::resume::Resume;
use super::status::{Phase, SendMode, StatusRow};
use super::tabs::title;
use super::transcript::Item;
use super::viewport::{visible, Visible};
use super::TaskState;

/// Whether the task is connected to its serve (the driver's `LinkState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkState {
    /// No stream has been up yet.
    #[default]
    Connecting,
    Live,
    /// The stream dropped; it is opened again with a growing wait.
    Lost,
    /// The driver ended.
    Stopped,
}

/// Which rows the list shows: what a window tells its driver of its list
/// (`TaskCall::Viewport`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Viewport {
    pub scroll_top: f32,
    pub height: f32,
    pub overscan: f32,
}

/// One task, as of one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskView {
    /// The status sentence's inputs and what the owner may do now.
    pub status: StatusRow,
    pub link: LinkState,
    /// The serve keeps refusing the stream: events are not followed.
    pub parked: bool,
    /// The history is still being read: the rows are the first pages only.
    pub loading: bool,
    pub history_complete: bool,
    /// The rows of the window the list last asked for.
    pub rows: Vec<Item>,
    /// For each of `rows`: a "Working" group that is going on.
    pub active: Vec<bool>,
    /// The name of the task for its tab, once the owner has written something.
    pub title: Option<String>,
    /// Which rows those are, and the padding before and after them.
    pub window: Visible,
    pub total_rows: usize,
    /// Waiting for the owner, oldest first.
    pub approvals: Vec<ApprovalInfo>,
    /// The last message was given up on with no sign that the serve got it.
    pub last_send_uncertain: bool,
    /// Commands the driver refused so far: a rise is "the last command did
    /// nothing" (see `Outbox`).
    pub ignored: u64,
    /// The composer's text as the driver left it (a failed send's words).
    pub draft: String,
    /// How many rows of the transcript are the owner's prompts.
    pub owner_rows: usize,
    /// Which driver this view is of; a new one has no viewport and no heights.
    pub driver: u64,
    /// What the side panel shows: the prompts and file changes of the whole
    /// task, bounded, and the usage once the driver has read it.
    pub panel: PanelFeed,
    /// Whether the serve was asked to make this past task live, and how that
    /// went. Not the driver's: the host sets it ([`TaskView::with_resume`]).
    pub resume: Resume,
}

impl TaskView {
    /// A task nothing is known of yet: no rows, connecting, not loading.
    pub fn empty(look_only: bool) -> TaskView {
        let task = TaskState::new(look_only);
        TaskView {
            link: LinkState::Connecting,
            ..TaskView::of_state(&task, Viewport::default(), 0)
        }
    }

    /// The view of `task` for the list `viewport` describes, as a driver whose
    /// stream is up and whose history is read would give it.
    pub fn of_state(task: &TaskState, viewport: Viewport, driver: u64) -> TaskView {
        let window = visible(
            &task.layout,
            viewport.scroll_top,
            viewport.height,
            viewport.overscan,
        );
        let rows = (task.transcript.items.get(window.start..window.end))
            .map_or_else(Vec::new, <[Item]>::to_vec);
        let active = (window.start..window.start + rows.len())
            .map(|i| task.group_active(i))
            .collect();
        TaskView {
            status: task.status(),
            link: LinkState::Live,
            parked: false,
            loading: false,
            history_complete: task.history_complete,
            rows,
            active,
            title: title(&task.transcript),
            window,
            total_rows: task.transcript.items.len(),
            approvals: task.run.approvals.clone(),
            last_send_uncertain: false,
            ignored: 0,
            draft: task.composer.text.clone(),
            owner_rows: (task.transcript.items.iter())
                .filter(|item| matches!(item, Item::User { .. }))
                .count(),
            driver,
            panel: PanelFeed::of_transcript(&task.transcript, task.history_complete),
            resume: Resume::None,
        }
    }

    /// A past task the serve is being asked to make live: no driver follows it
    /// yet, so nothing is known of its history and nothing can be sent.
    pub fn resuming(look_only: bool) -> TaskView {
        TaskView::empty(look_only).with_resume(Resume::Resuming)
    }

    /// This view with the state of the task's resume. While the serve is asked
    /// nothing can be sent or stopped. A failure is told only while the task is
    /// not connected: a task whose stream is up is live, whatever the answer
    /// of the call was (it may have worked after the window gave up on it).
    pub fn with_resume(mut self, resume: Resume) -> TaskView {
        self.resume = match resume {
            Resume::Failed(_) if self.link == LinkState::Live => Resume::None,
            other => other,
        };
        if self.resume.is_resuming() {
            self.status.can_stop = false;
            self.status.send = SendMode::Disabled(Phase::Offline);
        }
        self
    }

    /// Whether the composer could send `text` now.
    pub fn can_send(&self, text: &str) -> bool {
        Composer::with_text(text).can_submit(self.status.send)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{ResumeProblem, TaskEvent, UserKind};

    fn said(seq: u64, text: &str) -> TaskEvent {
        TaskEvent::UserMessage {
            seq,
            text: text.into(),
            images: 0,
            kind: UserKind::Prompt,
        }
    }

    const VP: Viewport = Viewport {
        scroll_top: 0.0,
        height: 300.0,
        overscan: 0.0,
    };

    #[test]
    fn a_long_task_is_a_window_of_rows_with_padding_for_the_rest() {
        let mut task = TaskState::new(false);
        for n in 1..=200 {
            task.apply(said(n, "x"));
        }
        let view = TaskView::of_state(&task, VP, 7);
        assert_eq!(
            (view.total_rows, view.owner_rows, view.driver),
            (200, 200, 7)
        );
        assert!(view.rows.len() < 10, "built {} rows", view.rows.len());
        let window = view.window;
        assert_eq!(window.start, 0);
        assert_eq!(view.active.len(), view.rows.len());
        assert!(window.after > 0.0 && window.before == 0.0);
        let far = Viewport {
            scroll_top: 9_000.0,
            ..VP
        };
        let later = TaskView::of_state(&task, far, 7).window;
        assert!(later.start > 100 && later.before > 0.0);
    }

    #[test]
    fn a_task_being_resumed_takes_nothing_and_a_failure_is_told_only_while_it_is_not_live() {
        let resuming = TaskView::resuming(false);
        assert!(resuming.resume.is_resuming());
        assert!(
            !resuming.can_send("hello"),
            "nothing is sent while it is asked"
        );
        assert!(!resuming.status.can_stop);
        let failed = Resume::Failed(ResumeProblem::NotFound);
        let parked = TaskView {
            link: LinkState::Connecting,
            ..TaskView::empty(false)
        };
        assert_eq!(parked.with_resume(failed).resume, failed);
        let live = TaskView::of_state(&TaskState::new(false), VP, 1);
        assert_eq!(live.with_resume(failed).resume, Resume::None);
        assert_eq!(TaskView::empty(false).resume, Resume::None);
    }

    #[test]
    fn the_name_the_groups_and_the_send_rule_come_from_the_model() {
        let mut task = TaskState::new(false);
        let view = TaskView::of_state(&task, VP, 1);
        assert_eq!(view.title, None);
        assert!(view.can_send("hello"), "an empty task takes a prompt");
        assert!(!view.can_send("  "), "a blank text is never sent");
        task.apply(said(1, "Put my invoices into folders"));
        task.apply(TaskEvent::ToolIntent {
            seq: 2,
            id: "e1".into(),
            tool: "read_file".into(),
            target: Some("a.pdf".into()),
        });
        let view = TaskView::of_state(&task, VP, 1);
        assert_eq!(view.title.as_deref(), Some("Put my invoices into folders"));
        assert_eq!(view.active, [false, true]);
        assert!(view.can_send("and more"));
        let empty = TaskView::empty(true);
        assert_eq!(
            (empty.window.end, empty.link, empty.status.look_only),
            (0, LinkState::Connecting, true)
        );
    }
}
