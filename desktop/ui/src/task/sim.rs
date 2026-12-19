//! A task with no serve behind it: the model's own state read as a driver's
//! view is.
//!
//! A window without a serve (a scene, the harness, a test) needs a
//! [`TaskView`] it can shape: a history, a turn going on, a list that scrolls.
//! A [`TaskSim`] holds the model's `TaskState` and the viewport the list last
//! asked for, answers the window's calls the way a driver does (the viewport,
//! the measured heights, the fold of a group, a prompt, a note, Stop) and gives
//! the view through the model's own `TaskView::of_state`, so what the window
//! draws from it is what it would draw from a driver. It starts no thread and
//! calls nothing.

use tole_desktop_model::task::{
    ListLayout, PanelFile, PanelUsage, TaskCall, TaskEvent, TaskState, TaskView, UserKind,
    Viewport, ASSUMED_ROW_HEIGHT,
};

/// One task read from a script of events.
#[derive(Debug, Clone)]
pub struct TaskSim {
    task: TaskState,
    viewport: Viewport,
    driver: u64,
    /// The next entry number a send of this simulation uses.
    seq: u64,
    /// Refuse a prompt or a note, as a task that is not connected does.
    refuse: bool,
    ignored: u64,
    loading: bool,
    /// The read of the history gave up before the end.
    gave_up: bool,
    /// What a serve that could list files and report usage would give the
    /// panel (a live serve cannot list files today).
    files: Option<Vec<PanelFile>>,
    usage: Option<PanelUsage>,
}

impl TaskSim {
    /// A task whose history is read and that is waiting for its first words.
    pub fn new(look_only: bool) -> Self {
        let mut task = TaskState::new(look_only);
        task.history_complete = true;
        TaskSim {
            task,
            viewport: Viewport::default(),
            driver: 1,
            seq: 1_000_000,
            refuse: false,
            ignored: 0,
            loading: false,
            gave_up: false,
            files: None,
            usage: None,
        }
    }

    /// Fold in events as a history page or the stream would deliver them.
    pub fn feed(&mut self, events: impl IntoIterator<Item = TaskEvent>) {
        for event in events {
            self.task.apply(event);
        }
    }

    /// The history is still being read (the page says it is opening).
    pub fn loading(mut self, on: bool) -> Self {
        self.loading = on;
        self
    }

    /// The files a serve that can list them would give the panel.
    pub fn with_files(mut self, files: Vec<PanelFile>) -> Self {
        self.files = Some(files);
        self
    }

    /// The usage a status read would give the panel.
    pub fn with_usage(mut self, usage: PanelUsage) -> Self {
        self.usage = Some(usage);
        self
    }

    /// The history was read only in part (the first pages).
    pub fn incomplete(mut self) -> Self {
        self.task.history_complete = false;
        self
    }

    /// The history read gave up before the end: the rows are all there will be.
    pub fn gave_up(mut self) -> Self {
        self.task.history_complete = false;
        self.gave_up = true;
        self
    }

    /// From now on a prompt or a note is refused (the driver raises `ignored`).
    pub fn refusing(&mut self, on: bool) {
        self.refuse = on;
    }

    /// The serve restarted: the task is read by a new driver, whose window
    /// starts at the top and which has no measured heights.
    pub fn restart(&mut self) {
        self.driver += 1;
        self.viewport = Viewport::default();
        self.task.layout = ListLayout::new(ASSUMED_ROW_HEIGHT);
        self.task.layout.set_len(self.task.transcript.items.len());
    }

    /// The task as the window reads it now.
    pub fn view(&self) -> TaskView {
        let mut view = TaskView::of_state(&self.task, self.viewport, self.driver);
        view.ignored = self.ignored;
        view.loading = self.loading;
        view.panel.complete &= !self.loading;
        view.panel.gave_up = self.gave_up;
        view.panel.files = self.files.clone();
        view.panel.usage = self.usage;
        view
    }

    /// The model's state, for a check that wants a row or a counter.
    pub fn state(&self) -> &TaskState {
        &self.task
    }

    /// Answer one call of the window, as a driver would. Whether it was taken:
    /// a refused prompt or note is not (and `ignored` rises).
    pub fn apply(&mut self, call: &TaskCall) -> bool {
        match call {
            TaskCall::Viewport {
                top,
                height,
                overscan,
            } => {
                if [*top, *height, *overscan].iter().all(|v| v.is_finite()) {
                    self.viewport = Viewport {
                        scroll_top: *top,
                        height: *height,
                        overscan: *overscan,
                    };
                }
            }
            TaskCall::Heights(heights) => {
                for (row, height) in heights {
                    self.task.layout.set_height(*row, *height);
                }
            }
            TaskCall::Toggle(row) => self.task.toggle_group(*row),
            TaskCall::Send(text) | TaskCall::Steer(text) => {
                if self.refuse {
                    self.ignored += 1;
                    return false;
                }
                let steer = matches!(call, TaskCall::Steer(_));
                self.seq += 1;
                self.feed([TaskEvent::UserMessage {
                    seq: self.seq,
                    text: text.clone(),
                    images: 0,
                    kind: if steer {
                        UserKind::Steer
                    } else {
                        UserKind::Prompt
                    },
                }]);
                if !steer {
                    self.feed([TaskEvent::Ready { busy: true }]);
                }
            }
            TaskCall::Stop => {
                self.task.press_stop();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::task::{Phase, SendMode};

    fn said(seq: u64) -> TaskEvent {
        TaskEvent::UserMessage {
            seq,
            text: "x".into(),
            images: 0,
            kind: UserKind::Prompt,
        }
    }

    #[test]
    fn the_window_follows_the_viewport_and_the_measured_heights() {
        let mut sim = TaskSim::new(false);
        sim.feed((1..=200).map(said));
        let call = |top| TaskCall::Viewport {
            top,
            height: 300.0,
            overscan: 0.0,
        };
        sim.apply(&call(0.0));
        let top = sim.view();
        assert_eq!((top.total_rows, top.window.start), (200, 0));
        let before = top.window.end;
        sim.apply(&TaskCall::Heights(vec![(0, 280.0)]));
        assert!(
            sim.view().window.end < before,
            "a taller row leaves room for fewer"
        );
        sim.apply(&call(f32::NAN));
        assert_eq!(
            sim.view().window.start,
            0,
            "a viewport that is no number is ignored"
        );
        sim.apply(&call(9_000.0));
        assert!(sim.view().window.start > 100);
    }

    #[test]
    fn a_prompt_starts_a_turn_a_note_does_not_and_a_refusal_is_counted() {
        let mut sim = TaskSim::new(false);
        assert!(sim.apply(&TaskCall::Send("tidy".into())));
        let view = sim.view();
        assert_eq!((view.status.phase, view.owner_rows), (Phase::Working, 1));
        assert_eq!(view.status.send, SendMode::Steer);
        assert!(sim.apply(&TaskCall::Steer("use folder B".into())));
        assert_eq!(sim.view().owner_rows, 2);
        sim.refusing(true);
        assert!(!sim.apply(&TaskCall::Steer("no".into())));
        let view = sim.view();
        assert_eq!((view.ignored, view.owner_rows), (1, 2));
        assert!(sim.apply(&TaskCall::Stop));
        assert_eq!(sim.view().status.phase, Phase::Stopping);
    }

    #[test]
    fn a_restart_is_a_new_driver_with_no_heights() {
        let mut sim = TaskSim::new(false);
        sim.feed((1..=50).map(said));
        sim.apply(&TaskCall::Heights(vec![(0, 280.0)]));
        let old = sim.view().driver;
        sim.restart();
        assert_ne!(sim.view().driver, old);
        assert_eq!(sim.view().window.start, 0);
        assert_eq!(sim.view().total_rows, 50);
    }
}
