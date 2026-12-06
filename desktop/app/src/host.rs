//! The host state: the shell model, and the pump that keeps it true to the app.
//!
//! [`LiveHost`] is the state of the Rune window. It owns the [`ShellModel`] the
//! shell draws ([`Host`]), the [`Slot`] with the live app, and the hooks of the
//! pages. [`LiveHost::pump`] is the one place the two meet, run on every Rune
//! frame (see `run`): in this order,
//!
//! 1. **the owner's presses go out**, each once: a notice button to
//!    `owner_action`, "New task" to `new_task` (in the folder it was pressed in),
//!    a task row to `open_task`. What a refused one says is the model's words
//!    on the home page ([`ShellModel::start_problem`]);
//! 2. **the app's state comes in**, when it said something changed (and on the
//!    first pump): the connection and the counts of the shell (`Source::refresh`),
//!    the serve and whether its buttons do anything and the sidebar's task list;
//! 3. **the pages' hooks run** ([`PageHooks`]), then the rail's usage gauge is
//!    asked for (every pump: it is about the page that is shown);
//! 4. **the clock moves** to the minute, which is the finest time a row shows.
//!
//! The pump never blocks: every call it makes returns at once (the `Source`
//! contract). It says whether the model changed, and when to look again for the
//! one change nothing wakes it for, the clock.

use std::fmt;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{Cx, El, Waker};
use tole_desktop::ui::{Source, Status};
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::{Action, ConnectionStatus, FolderId, OwnerAction, ServeState, ShellState};
use tole_rune_ui::{shell, Host, ShellModel};

use crate::hooks::{Frame, NoPages, PageHooks};
use crate::live::{Live, Slot};

/// The shell shows relative times down to the minute, so the clock is read again
/// at each minute and the model changes (and redraws) no more often than that.
const CLOCK_STEP_MS: u64 = 60_000;

/// What one [`LiveHost::pump`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pump {
    /// The model changed: draw it again.
    pub dirty: bool,
    /// Look again at the latest after this long, even if nothing wakes the
    /// loop (the clock moves on by itself).
    pub look_in: Duration,
}

/// The state of the Rune window.
pub struct LiveHost {
    shell: ShellModel,
    slot: Rc<Slot>,
    pages: Box<dyn PageHooks>,
    clock: Box<dyn Fn() -> u64>,
    /// An open of a task row that was refused: kept until the next press or
    /// until its cause is gone (see [`cause_holds`]).
    open_problem: Option<StartProblem>,
    /// The app was read at least once.
    refreshed: bool,
    /// The minute `shell.now_ms` was last set for.
    minute: Option<u64>,
}

impl fmt::Debug for LiveHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveHost")
            .field("serve", &self.shell.serve)
            .field("live", &self.slot.is_live())
            .field("refreshed", &self.refreshed)
            .finish_non_exhaustive()
    }
}

/// Whether what a refused open of a task row said is still true: "at most N
/// tasks" while N are open, "not connected" while the serve is not ready. The
/// notice goes with its cause (the owner closed a tab, the serve came up) and
/// is never kept past it. Any other refusal (a task that could not be opened)
/// is about that press, not about a state to read again, so it stays until the
/// next press.
fn cause_holds(problem: StartProblem, serve: &ServeState, open: usize) -> bool {
    match problem {
        StartProblem::TooMany { max } => open >= max,
        StartProblem::NotReady => !serve.is_ready(),
        StartProblem::Busy | StartProblem::ServeFailed | StartProblem::Other => true,
    }
}

/// Milliseconds since the Unix epoch by the system clock.
pub fn system_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

impl LiveHost {
    /// A host for the app in `slot`, showing `state` until the app speaks. No
    /// page is connected ([`NoPages`]) and the clock is the system's.
    pub fn new(state: ShellState, slot: Rc<Slot>) -> LiveHost {
        let mut shell = ShellModel::new(state);
        // The app is there to press the notice's buttons on, but nothing is
        // known about the serve until the first pump has asked.
        shell.actionable = slot.is_live();
        LiveHost {
            shell,
            slot,
            pages: Box::new(NoPages),
            clock: Box::new(system_now_ms),
            open_problem: None,
            refreshed: false,
            minute: None,
        }
    }

    /// A host whose app could not start (`reason` says why, in the app's words):
    /// the connection reads unreachable and the notice has no button, because
    /// there is no app to press it on. Nothing is running to end.
    pub fn unstarted(state: ShellState, slot: Rc<Slot>, reason: String) -> LiveHost {
        let mut host = LiveHost::new(state, slot);
        let status = Status::failed_to_start(reason);
        host.shell
            .dispatch(Action::SetConnectionStatus(ConnectionStatus::Unreachable));
        host.shell.serve = Some(status.serve);
        host.shell.actionable = status.actionable;
        host
    }

    /// Connect the pages: the hooks run on every pump.
    pub fn with_pages(mut self, pages: Box<dyn PageHooks>) -> LiveHost {
        self.pages = pages;
        self
    }

    /// Read time from `clock` (milliseconds since the Unix epoch) instead of the
    /// system's, for a test.
    pub fn with_clock(mut self, clock: Box<dyn Fn() -> u64>) -> LiveHost {
        self.clock = clock;
        self
    }

    /// The slot the app lives in (the window's state and `main` share it).
    pub fn slot(&self) -> &Rc<Slot> {
        &self.slot
    }

    /// Hand the app the event loop's waker, and wake the loop once, so the first
    /// pump runs without waiting for a change. Called once, by `setup`.
    pub fn attach_waker(&self, waker: Waker) {
        let wake = Waker::clone(&waker);
        let _ = self
            .slot
            .with(|live| live.set_wake(Box::new(move || wake())));
        waker();
    }

    /// End the app in order, once; the report is for stderr. `None` when there
    /// is no app (it never started, or it was ended already).
    pub fn quit_app(&self) -> Option<String> {
        self.slot.quit()
    }

    /// One turn of the loop between the model and the app. See the module docs.
    pub fn pump(&mut self) -> Pump {
        let mut dirty = self.forward_presses();
        let first = !self.refreshed;
        // Disjoint fields: the slot is read while the model is written.
        let slot = Rc::clone(&self.slot);
        let live = slot.with(|live| {
            let changed = live.changed() || first;
            if changed {
                self.read_app(live);
            }
            let hooked = self.run_hooks(live, changed);
            (changed, hooked)
        });
        if let Some((changed, hooked)) = live {
            self.refreshed = true;
            dirty |= changed | hooked;
        }
        dirty |= self.tick_clock();
        Pump {
            dirty,
            look_in: self.until_next_minute(),
        }
    }

    /// The owner's presses, each to the app once. Taken (and dropped) even when
    /// there is no app, so none waits for one. Returns whether any was taken.
    fn forward_presses(&mut self) -> bool {
        let action = self.shell.take_owner_action();
        let start = self.shell.take_start();
        let open = self.shell.take_open();
        if action.is_none() && start.is_none() && open.is_none() {
            return false;
        }
        let slot = Rc::clone(&self.slot);
        slot.with(|live| {
            if let Some(action) = action {
                live.owner_action(action);
            }
            if let Some(folder) = start {
                self.open_problem = None;
                live.new_task(self.folder_path(folder).as_deref());
            }
            if let Some(id) = open {
                self.open_problem = live.open_task(&id);
            }
            self.shell.start_problem = self.open_problem.or_else(|| live.new_task_problem());
        });
        true
    }

    /// The path of the folder a press named (`None`: the serve's workspace).
    fn folder_path(&self, folder: Option<FolderId>) -> Option<String> {
        let id = folder?;
        let found = self.shell.state.folders.iter().find(|f| f.id == id);
        found.map(|f| f.path.clone())
    }

    /// The app's state into the model: the shell's counts and connection, the
    /// serve, the problem of the last start, the task list and the usage.
    fn read_app(&mut self, live: &dyn Live) {
        let source: &dyn Source = live;
        let status = source.refresh(&mut self.shell.state);
        let open = source.open_tasks().len();
        if let Some(problem) = self.open_problem {
            if !cause_holds(problem, &status.serve, open) {
                self.open_problem = None;
            }
        }
        self.shell.serve = Some(status.serve);
        self.shell.actionable = status.actionable;
        self.shell.start_problem = self.open_problem.or_else(|| source.new_task_problem());
        let mut frame = Frame {
            source,
            shell: &mut self.shell,
            changed: true,
            now_ms: (self.clock)(),
            dirty: false,
        };
        let groups = self.pages.groups(&mut frame);
        self.shell.set_list(groups);
    }

    /// The four page hooks, in order, then the rail's gauge from what they left
    /// in the model (the page shown is the one the gauge is about, so it is
    /// asked on every pump and not only on a change of the app). Whether any of
    /// them changed the model on its own account (see [`Frame::dirty`]).
    fn run_hooks(&mut self, live: &dyn Live, changed: bool) -> bool {
        let mut frame = Frame {
            source: live,
            shell: &mut self.shell,
            changed,
            now_ms: (self.clock)(),
            dirty: false,
        };
        self.pages.approvals(&mut frame);
        self.pages.automations(&mut frame);
        self.pages.skills(&mut frame);
        self.pages.tasks(&mut frame);
        let usage = self.pages.usage(&mut frame);
        let moved = frame.shell.usage != usage;
        frame.shell.usage = usage;
        frame.dirty | moved
    }

    /// `now_ms` moves to the clock when the minute changed.
    fn tick_clock(&mut self) -> bool {
        let now = (self.clock)();
        let minute = now / CLOCK_STEP_MS;
        if self.minute == Some(minute) {
            return false;
        }
        self.minute = Some(minute);
        self.shell.now_ms = now;
        true
    }

    fn until_next_minute(&self) -> Duration {
        let now = (self.clock)();
        // A little past the boundary, so the minute has changed when it wakes.
        Duration::from_millis(CLOCK_STEP_MS - now % CLOCK_STEP_MS + 50)
    }

    /// The owner's press of a notice button, as the shell records it, for tests
    /// that press without a window.
    pub fn press_owner_action(&mut self, action: OwnerAction) {
        self.shell.press_owner_action(action);
    }
}

impl Host for LiveHost {
    fn shell(&self) -> &ShellModel {
        &self.shell
    }

    fn shell_mut(&mut self) -> &mut ShellModel {
        &mut self.shell
    }
}

/// The window's view: the shell, with the page its model picks.
pub fn view(host: &LiveHost, _: &mut Cx<LiveHost>) -> El {
    shell::shell::<LiveHost>(&host.shell)
}
