//! The host state: the shell model, and the pump that keeps it true to the app.
//!
//! [`LiveHost`] is the state of the Rune window. It owns the [`ShellModel`] the
//! shell draws ([`Host`]), the [`Slot`] with the live app, and the hooks of the
//! pages. [`LiveHost::pump`] is the one place the two meet, run on every Rune
//! frame (see `run`): in this order,
//!
//! 1. **the owner's presses go out**, each once: a notice button to
//!    `owner_action`, "Start" to `new_task` (in the folder it was pressed in; see
//!    [`start`](crate::start): the words it carries go to the new task once it
//!    is open), a task row to `open_task`. What a refused one says is the
//!    model's words on the home page ([`ShellModel::start_problem`]);
//!    "Open the folder" is the one press that does not go to the app: the
//!    opener ([`crate::opener`]) is asked at once (its disk work is on a thread
//!    of its own) and its answer, on this pump or a later one, goes to the
//!    task's page;
//! 2. **the app's state comes in**, when it said something changed (and on the
//!    first pump): the connection and the counts of the shell (`Source::refresh`),
//!    the serve and whether its buttons do anything and the sidebar's task list;
//! 3. **the pages' hooks run** ([`PageHooks`]), then the rail's usage gauge is
//!    asked for (every pump: it is about the page that is shown), then a start
//!    from the home page that the app has not answered is looked at (the task
//!    page knows the task it made by then);
//!    The moments (`ShellModel::moments`) are fed here too: how each list was
//!    last read, when the app said something changed;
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
use tole_desktop_model::{
    Action, ConnectionStatus, FolderId, OpenOutcome, OwnerAction, Reads, ServeState, ShellState,
};
use tole_rune_ui::{shell, Host, ShellModel};

use crate::hooks::{Frame, NoPages, PageHooks};
use crate::live::{Live, Slot};
use crate::opener::{FolderOpener, SystemOpener};
use crate::start::{self, Outcome, Starting};

/// The shell shows relative times down to the minute, so the clock is read again
/// at each minute and the model changes (and redraws) no more often than that.
const CLOCK_STEP_MS: u64 = 60_000;

/// The most opens of a folder the opener may be asked for at once.
const MAX_OPENING: usize = 4;

/// While an open has not been answered, look again this often (the opener
/// answers from its own thread and wakes nothing).
const OPENING_STEP: Duration = Duration::from_millis(100);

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
    pub(super) shell: ShellModel,
    pub(super) slot: Rc<Slot>,
    pub(super) pages: Box<dyn PageHooks>,
    pub(super) clock: Box<dyn Fn() -> u64>,
    /// Shows a folder in the file manager: "Open the folder".
    opener: Box<dyn FolderOpener>,
    /// The opens the opener has not answered: its ticket and the task.
    opening: Vec<(u64, String)>,
    /// The ticket of the next open.
    next_ticket: u64,
    /// An open of a task row that was refused: kept until the next press or
    /// until its cause is gone (see [`cause_holds`]).
    pub(super) open_problem: Option<StartProblem>,
    /// A start from the home page the app has not answered yet.
    pub(super) starting: Option<Starting>,
    /// The app was read at least once.
    pub(super) refreshed: bool,
    /// The minute `shell.now_ms` was last set for.
    pub(super) minute: Option<u64>,
    /// The stored sidebar preferences, as the file holds them. A model whose
    /// preferences differ is saved (the owner's #1387 persistence).
    pub(super) stored_prefs: Option<crate::prefs_store::StoredPrefs>,
    /// When the preferences last drifted from the stored ones (the host's
    /// clock, in ms). The save is debounced: a sidebar drag changes the width
    /// every frame, and writing per frame would stutter it.
    pub(super) last_change_ms: Option<u64>,
    /// The debounce window in ms (DEBOUNCE_MS; a test can set 0).
    pub(super) debounce_ms: u64,
    /// Saves the preferences: injected, so the tests can point it at a
    /// temporary directory.
    pub(super) save_prefs: Option<PrefsSaver>,
}

/// The saver the host calls when the sidebar preferences drift: words when
/// the file could not be written.
pub type PrefsSaver = Box<dyn Fn(&tole_desktop_model::ViewPrefs) -> Result<(), String>>;

/// How long the preferences must be stable before a save runs: a sidebar
/// drag changes the width every frame, and writing per frame stutters it.
pub(super) const DEBOUNCE_MS: u64 = 1_000;

impl LiveHost {}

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
        // This host draws the first-setup and recovery moments: it reports how
        // each list was read (nothing is known until the first pump).
        shell.moments = Some(Reads::none());
        LiveHost {
            shell,
            slot,
            pages: Box::new(NoPages),
            clock: Box::new(system_now_ms),
            opener: Box::new(SystemOpener::default()),
            opening: Vec::new(),
            next_ticket: 0,
            open_problem: None,
            starting: None,
            refreshed: false,
            minute: None,
            stored_prefs: None,
            save_prefs: None,
            last_change_ms: None,
            debounce_ms: DEBOUNCE_MS,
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

    /// Open folders with `opener` instead of the computer's file manager, for a
    /// test.
    pub fn with_opener(mut self, opener: Box<dyn FolderOpener>) -> LiveHost {
        self.opener = opener;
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
    pub fn quit_app(&mut self) -> Option<String> {
        // A pending debounced save is flushed here: the owner closing the
        // window must not lose the last change (the pump's save only runs
        // while the window pumps).
        self.flush_pending_prefs();
        self.slot.quit()
    }

    /// Saves the pending preferences now, if the model's drifted from the
    /// stored ones. Called from `quit_app`; the pump's own save is debounced.
    pub fn flush_pending_prefs(&mut self) {
        if let Some(saver) = self.save_prefs.as_ref() {
            let window_width = tole_desktop_model::tokens::size::WINDOW_WIDTH as u32;
            let now = crate::prefs_store::StoredPrefs::of(&self.shell.prefs, window_width);
            // Compared with what was stored, not with the debounce clock: a
            // change made after the last pump is still saved on quit.
            if self.stored_prefs.as_ref() == Some(&now) {
                return;
            }
            self.last_change_ms = None;
            self.stored_prefs = Some(now);
            if let Err(why) = saver(&self.shell.prefs) {
                eprintln!("tole-desktop-rune: the sidebar preferences could not be stored: {why}");
            }
        }
    }

    /// One turn of the loop between the model and the app. See the module docs.
    pub fn pump(&mut self) -> Pump {
        let mut dirty = self.forward_presses();
        dirty |= self.open_folders();
        let first = !self.refreshed;
        // Disjoint fields: the slot is read while the model is written.
        let slot = Rc::clone(&self.slot);
        let live = slot.with(|live| {
            let changed = live.changed() || first;
            if changed {
                self.read_app(live);
            }
            let hooked = self.run_hooks(live, changed);
            // After the hooks: the task page must know the task a start made.
            let started = self.poll_start(live);
            (changed, hooked | started)
        });
        match live {
            Some((changed, hooked)) => {
                self.refreshed = true;
                dirty |= changed | hooked;
            }
            None => dirty |= self.abandon_start(),
        }
        dirty |= self.tick_clock();
        self.save_prefs_when_changed();
        // A pending debounced save needs a wake-up before the next minute,
        // else the change would wait until the minute tick to be written; an
        // open of a folder that is still out is looked at again soon.
        let prefs_pending = self.last_change_ms.is_some();
        let base = if prefs_pending {
            std::time::Duration::from_millis(self.debounce_ms)
        } else {
            self.until_next_minute()
        };
        let look_in = base.min(if self.opening.is_empty() {
            Duration::MAX
        } else {
            OPENING_STEP
        });
        Pump { dirty, look_in }
    }

    /// The owner's presses, each to the app once. Taken (and dropped) even when
    /// there is no app, so none waits for one; a start that cannot be made for
    /// that reason gives its words back. Returns whether any was taken.
    fn forward_presses(&mut self) -> bool {
        let action = self.shell.take_owner_action();
        let start = self.shell.take_start();
        let open = self.shell.take_open();
        if action.is_none() && start.is_none() && open.is_none() {
            return false;
        }
        let pressed_start = start.is_some();
        let slot = Rc::clone(&self.slot);
        let served = slot.with(|live| {
            if let Some(action) = action {
                live.owner_action(action);
            }
            if let Some(start) = start {
                self.open_problem = None;
                let path = self.folder_path(start.folder);
                self.starting = Starting::begin(live, &mut self.shell, path.as_deref());
            }
            if let Some(id) = open {
                self.open_problem = live.open_task(&id);
                if self.open_problem.is_none() {
                    if let Some(starting) = &mut self.starting {
                        starting.opened(&id);
                    }
                }
            }
            self.settle_problem(live);
        });
        if served.is_none() && pressed_start {
            start::abandon(&mut self.shell);
        }
        true
    }

    /// The folders the owner asked to open, each once, to the opener, and the
    /// answers it has for earlier ones, to the pages of their tasks. Needs no
    /// app (the serve is not asked) and never waits: the opener does its disk
    /// work elsewhere. A press for a task whose open has not been answered
    /// waits for that answer and is dropped, and so is one past
    /// [`MAX_OPENING`] (said as a failure). Whether the model changed.
    fn open_folders(&mut self) -> bool {
        let mut any = false;
        for request in self.shell.take_folder_requests() {
            any = true;
            if self.opening.iter().any(|(_, task)| *task == request.task) {
                continue;
            }
            if self.opening.len() >= MAX_OPENING {
                self.shell.folder_opened(&request.task, OpenOutcome::Failed);
                continue;
            }
            let ticket = self.next_ticket;
            self.next_ticket += 1;
            self.opening.push((ticket, request.task));
            self.opener.start(ticket, &request.target);
        }
        for (ticket, outcome) in self.opener.finished() {
            if let Some(at) = self.opening.iter().position(|(t, _)| *t == ticket) {
                let (_, task) = self.opening.remove(at);
                self.shell.folder_opened(&task, outcome);
                any = true;
            }
        }
        any
    }

    /// A start from the home page that the app has not answered: look at the
    /// app. Whether the model changed. A task that is open now may have taken
    /// its first message already (its view says it can take a prompt), and the
    /// call goes out here, not on a next pump nothing may wake.
    fn poll_start(&mut self, live: &dyn Live) -> bool {
        let Some(starting) = &self.starting else {
            return false;
        };
        let outcome = starting.poll(live, &mut self.shell);
        if outcome == Outcome::Waiting {
            return false;
        }
        self.starting = None;
        if outcome == Outcome::Started {
            let mut frame = Frame {
                source: live,
                shell: &mut self.shell,
                changed: false,
                now_ms: (self.clock)(),
                dirty: false,
            };
            self.pages.tasks(&mut frame);
        }
        true
    }

    /// There is no app any more: a start that was waiting for it cannot end
    /// any other way, and its words come back. Whether the model changed.
    fn abandon_start(&mut self) -> bool {
        if self.starting.take().is_none() {
            return false;
        }
        start::abandon(&mut self.shell);
        true
    }

    /// The path of the folder a press named (`None`: the serve's workspace).
    fn folder_path(&self, folder: Option<FolderId>) -> Option<String> {
        let id = folder?;
        let found = self.shell.state.folders.iter().find(|f| f.id == id);
        found.map(|f| f.path.clone())
    }

    /// What the app says of the last try into the model, which decides what the
    /// page shows: the problem of a failed start stays until the next press or
    /// its cause is gone (an unknown serve keeps it).
    fn settle_problem(&mut self, source: &dyn Source) {
        let open = source.open_tasks().len();
        let serve = self.shell.serve.clone();
        let seen = self.open_problem.or_else(|| source.new_task_problem());
        self.shell.settle_start_problem(seen, |problem| {
            serve.as_ref().is_none_or(|s| cause_holds(problem, s, open))
        });
    }

    /// The app's state into the model: the shell's counts and connection, the
    /// serve, the problem of the last start, the task list.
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
        self.settle_problem(source);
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

    /// The page hooks, in order, then the rail's gauge from what they left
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
        self.pages.discussions(&mut frame);
        self.pages.skills(&mut frame);
        self.pages.settings(&mut frame);
        self.pages.tasks(&mut frame);
        let usage = self.pages.usage(&mut frame);
        let moved = frame.shell.usage != usage;
        frame.shell.usage = usage;
        // How each list was last read changes only when the app says something
        // changed: a quiet pump asks nothing of the drivers.
        let mut read_again = false;
        if changed {
            let reads = self.pages.reads(&mut frame);
            if frame.shell.moments.as_ref() != Some(&reads) {
                frame.shell.moments = Some(reads);
                read_again = true;
            }
        }
        frame.dirty | moved | read_again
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
