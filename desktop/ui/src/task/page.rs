//! The task page's state: which open task fills the main area, what each open
//! task's list and composer hold, and the calls the page makes for its host.
//!
//! The host (the app, later; a [`TaskSim`] in a window with no serve) gives the
//! page what it knows: the open tasks ([`TaskPage::set_open`]) and a
//! [`TaskView`] of each ([`TaskPage::set_view`]). The page answers with plain
//! data it records for the host to take, the way [`ShellModel`] records the
//! presses of the shell: the calls of a task for its driver
//! ([`TaskPage::take_calls`]: the viewport, the measured heights, a fold, a
//! prompt, a note, Stop) and the tabs the owner closed
//! ([`TaskPage::take_closed`]). Every rule is the model's (`Tabs`, `Pane`,
//! `Composer`, `Outbox`, `task_stops`); this keeps what a window keeps and
//! calls them in the order a frame needs.
//!
//! [`ShellModel`]: crate::ShellModel

use std::collections::{HashMap, HashSet};

use rune::TextEdit;
use tole_desktop_model::printable;
use tole_desktop_model::task::{
    is_session_id, task_stops, AttachError, AttachmentId, CardStops, Composer, DoneStops, Enter,
    EnterOutcome, FirstMessage, ImageRoute, Outbox, Pane, PanelShown, PanelTab, Seen, SendMode,
    StopsOf, Tabs, TaskCall, TaskDone, TaskPanel, TaskStop, TaskView, Tray, MAX_OPEN_TASKS,
    MAX_TITLE_CHARS,
};

mod done;
mod first;
mod layout;
mod panel;

pub use done::DoneUi;

use super::settle::Measured;
use super::sim::TaskSim;

/// What a task call of this window carries besides words. `TaskCall::Send`
/// holds a `String` and the driver sends no `images` with it, so the tray is
/// drawn and kept but a message is not sent while it holds an image (the
/// model's `Tray::holds_back`). The serve takes images (`POST
/// /sessions/{id}/images`, then `images` on the prompt); the day a call carries
/// them, this is `ImageRoute::Images` and the attach button gets a file dialog.
pub const IMAGE_ROUTE: ImageRoute = ImageRoute::TextOnly;

/// An open task, as the host lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenTask {
    pub id: String,
    /// The name for its tab, once the owner has written something.
    pub title: Option<String>,
}

/// What a report of the toolkit changed: where to move the list, and whether
/// the view must be built again (a handler that changed nothing the view reads
/// says `Tx::live_only`, so a scroll builds no view).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Settle {
    pub scroll_to: Option<f32>,
    /// The move goes to the end of the content: the toolkit then clamps it to
    /// the end it has measured, which rows still being laid out can move.
    pub to_end: bool,
    pub changed: bool,
}

/// One open task as the window keeps it, beside what its view says.
#[derive(Debug, Clone)]
pub struct TaskPane {
    pub list: Pane,
    /// Rows whose "Show technical details" is open (the window's own switch).
    pub technical: HashSet<usize>,
    pub composer: TextEdit,
    pub outbox: Outbox,
    /// The images added to the message being written (names and sizes only).
    pub tray: Tray,
    /// The words a start on the home page handed over, until they are sent
    /// or the owner changes the box.
    pub first: Option<FirstMessage>,
    /// The last send was refused as it was made: the words are back, and the
    /// note stays while the same driver is in the same state.
    pub refused: Option<(u64, SendMode)>,
    /// What the host last said of the task (nothing yet: connecting, no rows).
    pub view: TaskView,
    pub measured: Measured,
    /// The side panel: the owner's tab, search and sort, and what the host's
    /// views last said (`TaskView::panel`).
    pub panel: TaskPanel,
    /// The text of the Files search box; the panel keeps the cleaned form.
    pub search: TextEdit,
    /// The Done card's details switch and the last answer of "Open the folder".
    pub done: DoneUi,
}

impl TaskPane {
    fn new() -> Self {
        TaskPane {
            list: Pane::default(),
            technical: HashSet::new(),
            composer: TextEdit::default(),
            outbox: Outbox::default(),
            tray: Tray::default(),
            first: None,
            refused: None,
            view: TaskView::empty(false),
            measured: Measured::default(),
            panel: TaskPanel::default(),
            search: TextEdit::default(),
            done: DoneUi::default(),
        }
    }

    /// Whether the words in the box could be sent now: the task takes them and
    /// the tray holds no image this window cannot send.
    pub fn can_send(&self) -> bool {
        self.view.can_send(&self.composer.text) && !self.tray.holds_back(IMAGE_ROUTE)
    }

    /// Whether the list offers "Jump to latest" as of its last frame.
    pub fn away(&self) -> bool {
        let m = &self.measured;
        self.list.away(m.top, m.height, m.total)
    }
}

/// The open tasks, which one is shown, and the calls waiting for the host.
#[derive(Debug, Clone, Default)]
pub struct TaskPage {
    tabs: Tabs,
    open: Vec<OpenTask>,
    panes: HashMap<String, TaskPane>,
    calls: Vec<(String, TaskCall)>,
    closed: Vec<String>,
    /// Tasks read from a script instead of a serve (a scene, a test): their
    /// calls are answered at once and never reach a host.
    sims: HashMap<String, TaskSim>,
    /// What a field edits when its task is gone (never shown).
    spare: TextEdit,
    /// "New task" was pressed while [`MAX_OPEN_TASKS`] are open.
    full: bool,
}

impl TaskPage {
    // ---- what the views read ----

    /// The task in the main area, if one is shown and open.
    pub fn shown(&self) -> Option<&str> {
        self.tabs.shown().filter(|id| self.is_open(id))
    }

    fn is_open(&self, id: &str) -> bool {
        self.open.iter().any(|t| t.id == id)
    }

    /// The open tasks, in the order they were opened.
    pub fn open(&self) -> &[OpenTask] {
        &self.open
    }

    /// The view the host last gave for `id`.
    pub fn view(&self, id: &str) -> Option<&TaskView> {
        self.panes.get(id).map(|p| &p.view)
    }

    pub fn pane(&self, id: &str) -> Option<&TaskPane> {
        self.panes.get(id)
    }

    /// The words in the composer of `id`.
    pub fn composer_text(&self, id: &str) -> Option<&str> {
        self.panes.get(id).map(|p| p.composer.text.as_str())
    }

    /// Whether the list of `id` is scrolled away from the end of a running task.
    pub fn away(&self, id: &str) -> bool {
        self.panes.get(id).is_some_and(TaskPane::away)
    }

    /// Whether the list of `id` follows the end of a running task.
    pub fn following(&self, id: &str) -> bool {
        self.panes.get(id).is_none_or(|p| p.list.following())
    }

    /// Whether the note about a refused send is up for `id`.
    pub fn refused(&self, id: &str) -> bool {
        self.panes.get(id).is_some_and(|p| p.refused.is_some())
    }

    /// "New task" was pressed while every tab is taken: the strip says so.
    pub fn full(&self) -> bool {
        self.full
    }

    /// The name of the tab at `at`: the live name of its task, else the one the
    /// host listed.
    pub fn tab_title(&self, at: usize) -> Option<String> {
        let task = self.open.get(at)?;
        let live = self.view(&task.id).and_then(|v| v.title.clone());
        live.or_else(|| task.title.clone())
    }

    /// The controls Tab visits on the page, by the model's order; empty when no
    /// task is shown or its view has not come yet. `card` is the card of the
    /// request the task waits on, which the queue knows and the page does not;
    /// `folder` says the shown task's folder is known (the shell's groups and
    /// folders know it, the page does not): "Open the folder" is then drawn.
    pub fn stops(&self, card: Option<CardStops>, folder: bool) -> Vec<TaskStop> {
        let Some(pane) = self.shown().and_then(|id| self.panes.get(id)) else {
            return Vec::new();
        };
        task_stops(&StopsOf {
            tabs: self.open.len(),
            view: &pane.view,
            away: pane.away(),
            can_send: pane.can_send(),
            images: pane.tray.items(),
            card,
            panel: PanelShown {
                open: pane.panel.is_open(),
                controls: pane.panel.files_controls(),
                folder: folder && pane.panel.selected() == PanelTab::Files,
            },
            done: TaskDone::of(&pane.view, &pane.panel).map(|d| DoneStops {
                folder,
                details: d.has_details(),
            }),
        })
    }

    // ---- what the host gives ----

    /// The open tasks changed (`open` in the order they were opened, at most
    /// [`MAX_OPEN_TASKS`]): a task that appeared is shown, the newest if
    /// several did; one that is gone lets go of what the window kept of it.
    pub fn set_open(&mut self, open: Vec<OpenTask>) {
        let open: Vec<OpenTask> = open
            .into_iter()
            // An id outside the serve's own rule is never opened: it goes into
            // element keys, which are never cleaned.
            .filter(|t| is_session_id(&t.id))
            .take(MAX_OPEN_TASKS)
            .map(|t| OpenTask {
                title: t
                    .title
                    .map(|name| printable(&name, MAX_TITLE_CHARS))
                    .filter(|name| !name.is_empty()),
                ..t
            })
            .collect();
        let ids: Vec<String> = open.iter().map(|t| t.id.clone()).collect();
        self.tabs.watch(&ids);
        self.panes.retain(|id, _| ids.contains(id));
        self.sims.retain(|id, _| ids.contains(id));
        for id in &ids {
            self.panes.entry(id.clone()).or_insert_with(TaskPane::new);
        }
        self.full &= open.len() >= MAX_OPEN_TASKS;
        self.open = open;
    }

    /// The host's view of `id`. A send the driver refused brings its words
    /// back into the box (`Outbox`), and a new driver is given the viewport
    /// and the heights again.
    pub fn set_view(&mut self, id: &str, view: TaskView) {
        if !self.is_open(id) {
            return;
        }
        let pane = self
            .panes
            .entry(id.to_owned())
            .or_insert_with(TaskPane::new);
        pane.list.driver(view.driver);
        if pane
            .refused
            .is_some_and(|at| at != (view.driver, view.status.send))
        {
            pane.refused = None;
        }
        let seen = Seen {
            ignored: view.ignored,
            draft: &view.draft,
            owner_rows: view.owner_rows,
        };
        if let Some(back) = pane.outbox.back(&seen, &pane.composer.text) {
            pane.composer.replace_text(back);
        }
        if pane.view.driver != view.driver {
            // The new driver has no heights and no viewport of ours.
            pane.measured.last = None;
        }
        pane.panel.adopt(&view.panel, view.loading);
        pane.view = view;
        self.settle_first(id);
    }

    /// The calls the page made for the drivers, in order, once.
    pub fn take_calls(&mut self) -> Vec<(String, TaskCall)> {
        std::mem::take(&mut self.calls)
    }

    /// The tabs the owner closed, once: the host lets go of those tasks.
    pub fn take_closed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.closed)
    }

    /// `call`, just made for `id`, was refused as it was made (the task is not
    /// open, not connected). When it is the Send or Steer that carries the
    /// message on its way, the words are back in the box and the note says so;
    /// a refused viewport, heights, fold or Stop call is not the message's and
    /// leaves the box as it is (the model's `Outbox::take_refused`).
    pub fn call_refused(&mut self, id: &str, call: &TaskCall) {
        let Some(pane) = self.panes.get_mut(id) else {
            return;
        };
        let Some(sent) = pane.outbox.take_refused(call) else {
            return;
        };
        let mode = sent.mode;
        let mut draft = Composer::with_text(pane.composer.text.clone());
        draft.restore(sent);
        pane.composer.replace_text(draft.text);
        let driver = pane.view.driver;
        pane.refused = Some((driver, mode));
    }

    /// Show tasks read from a script: each is open, `shown` is in the main
    /// area (none: a section is), and their calls are answered at once (a
    /// window with no serve).
    pub fn preview(&mut self, tasks: Vec<(String, TaskSim)>, shown: Option<&str>) {
        let open = tasks
            .iter()
            .map(|(id, sim)| OpenTask {
                id: id.clone(),
                title: sim.view().title,
            })
            .collect();
        self.sims = tasks.into_iter().collect();
        self.set_open(open);
        let ids: Vec<String> = self.open.iter().map(|t| t.id.clone()).collect();
        for id in ids {
            self.refresh(&id);
        }
        match shown {
            Some(id) => self.show(id),
            None => self.leave(),
        }
    }

    /// The simulated task `id` changed: the page reads its view again.
    pub fn refresh(&mut self, id: &str) {
        if let Some(view) = self.sims.get(id).map(TaskSim::view) {
            self.set_view(id, view);
        }
    }

    /// The simulation of `id`, to feed it more events; call
    /// [`TaskPage::refresh`] after.
    pub fn sim_mut(&mut self, id: &str) -> Option<&mut TaskSim> {
        self.sims.get_mut(id)
    }

    // ---- presses ----

    /// A tab was chosen: its task takes the area.
    pub fn show(&mut self, id: &str) {
        if self.is_open(id) {
            self.tabs.show(id);
        }
    }

    /// A section or the home page takes the area; the tasks stay open.
    pub fn leave(&mut self) {
        self.tabs.leave();
    }

    /// The strip's "New task": whether another task can be opened (the home
    /// page then takes the area). With every tab taken it says so instead.
    pub fn new_task(&mut self) -> bool {
        self.full = self.open.len() >= MAX_OPEN_TASKS;
        !self.full
    }

    /// The tab's close button: the window lets go of the task, and the
    /// neighbouring tab (or the page behind) takes its place. Words typed in
    /// its composer and not sent go with it.
    pub fn close(&mut self, id: &str) {
        if !self.is_open(id) {
            return;
        }
        let ids: Vec<String> = self.open.iter().map(|t| t.id.clone()).collect();
        let next = Tabs::after_close(&ids, id);
        let was_shown = self.tabs.shown() == Some(id);
        self.panes.remove(id);
        self.sims.remove(id);
        self.open.retain(|t| t.id != id);
        self.closed.push(id.to_owned());
        self.full = false;
        let rest: Vec<String> = self.open.iter().map(|t| t.id.clone()).collect();
        self.tabs.watch(&rest);
        if was_shown {
            match next {
                Some(next) => self.tabs.show(&next),
                None => self.tabs.leave(),
            }
        }
    }

    /// Stop: the driver stops the running turn if the model allows.
    pub fn stop(&mut self, id: &str) {
        if self.view(id).is_some_and(|v| v.status.can_stop) {
            self.push(id, TaskCall::Stop);
        }
    }

    /// A "Working" group was pressed: the driver folds or opens it.
    pub fn toggle_group(&mut self, id: &str, row: usize) {
        self.push(id, TaskCall::Toggle(row));
    }

    /// "Show technical details" was pressed: the window's own switch.
    pub fn toggle_technical(&mut self, id: &str, row: usize) {
        if let Some(pane) = self.panes.get_mut(id) {
            if !pane.technical.remove(&row) {
                pane.technical.insert(row);
            }
        }
    }

    /// "Jump to latest" was pressed: the list follows again, and the next
    /// settle (a frame of it, or [`TaskPage::settle`] at once) moves it.
    pub fn jump(&mut self, id: &str) {
        if let Some(pane) = self.panes.get_mut(id) {
            pane.list.jump();
            pane.measured.last = None;
        }
    }

    /// Enter in the box of `id`, or its send button. Whether the words were
    /// sent: a line break, an input method and nothing to send are the box's.
    pub fn enter(&mut self, id: &str, shift: bool) -> bool {
        let Some(pane) = self.panes.get_mut(id) else {
            return false;
        };
        if pane.tray.holds_back(IMAGE_ROUTE) {
            // The words stay in the box and the composer says why.
            return false;
        }
        let view = &pane.view;
        let (mode, ignored, owner_rows) = (view.status.send, view.ignored, view.owner_rows);
        let draft = view.draft.clone();
        let composing = pane.composer.is_composing();
        let mut words = Composer::with_text(pane.composer.text.clone());
        let EnterOutcome::Submit(sent) = words.enter(Enter { shift, composing }, mode) else {
            return false;
        };
        let call = match sent.mode {
            SendMode::Send => TaskCall::Send(sent.text.clone()),
            SendMode::Steer => TaskCall::Steer(sent.text.clone()),
            SendMode::Disabled(_) => return false,
        };
        pane.refused = None;
        pane.composer.replace_text("");
        let seen = Seen {
            ignored,
            draft: &draft,
            owner_rows,
        };
        pane.outbox.sent(sent, &seen);
        self.push(id, call);
        true
    }

    /// An image, by its file name and size (a file dialog reads both, with a
    /// cap; nothing here reads a file), joins the message being written in `id`.
    /// `None` when `id` is not open; else the model's answer (the image was
    /// added, or why it was not).
    pub fn attach(
        &mut self,
        id: &str,
        name: &str,
        bytes: u64,
    ) -> Option<Result<AttachmentId, AttachError>> {
        Some(self.panes.get_mut(id)?.tray.attach(name, bytes))
    }

    /// The remove button of an image of the tray of `id`.
    pub fn remove_image(&mut self, id: &str, image: AttachmentId) {
        if let Some(pane) = self.panes.get_mut(id) {
            pane.tray.remove(image);
        }
    }

    /// The text input of `id` to edit (a spare one for a task that is gone).
    pub fn composer_mut(&mut self, id: &str) -> &mut TextEdit {
        match self.panes.get_mut(id) {
            Some(pane) => &mut pane.composer,
            None => &mut self.spare,
        }
    }
}
