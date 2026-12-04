//! A double of the app behind the window, and a few helpers. Each test file
//! includes this with `mod common;`, so an item one file does not use is not
//! dead code.
#![allow(dead_code)]

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use tole_desktop::app::Boot;
use tole_desktop::backend::TaskRefused;
use tole_desktop::driver::task::{LinkState, TaskView};
use tole_desktop::ui::{Source, Status, TaskCall};
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::task::{status_row, Phase, Run, Transcript, Visible};
use tole_desktop_model::{Action, Badge, OwnerAction, ServeState, ShellState};
use tole_rune_app::host::LiveHost;
use tole_rune_app::live::{Live, Slot, Wake};

/// What the double says and what it was asked, shared between the double (which
/// sits in the host's slot) and the test (which scripts and reads it).
pub struct Inner {
    // What it says.
    pub serve: ServeState,
    pub approvals: Badge,
    pub skills: Badge,
    pub automations: Badge,
    /// There is an app to press the notice's button on.
    pub actionable: bool,
    /// The next `changed()` answers true (then clears, like the real signal).
    pub changed: bool,
    pub tasks: Vec<(String, Option<TaskView>)>,
    /// What `open_task` answers.
    pub open_answer: Option<StartProblem>,
    /// What `new_task_problem` answers.
    pub new_task_answer: Option<StartProblem>,
    // What it was asked, in order.
    pub log: Vec<String>,
    pub owner_actions: Vec<OwnerAction>,
    pub new_tasks: Vec<Option<String>>,
    pub opens: Vec<String>,
    pub closed: Vec<String>,
    pub task_calls: Vec<String>,
    pub refreshes: usize,
    pub wake: Option<Wake>,
}

pub type Handle = Rc<RefCell<Inner>>;

impl Inner {
    fn new() -> Inner {
        Inner {
            serve: ServeState::Starting,
            approvals: Badge::Unknown,
            skills: Badge::Unknown,
            automations: Badge::Unknown,
            actionable: true,
            changed: false,
            tasks: Vec::new(),
            open_answer: None,
            new_task_answer: None,
            log: Vec::new(),
            owner_actions: Vec::new(),
            new_tasks: Vec::new(),
            opens: Vec::new(),
            closed: Vec::new(),
            task_calls: Vec::new(),
            refreshes: 0,
            wake: None,
        }
    }
}

/// The double. It applies to the shell what the backend's view would
/// (`backend::shell::actions`): the connection of the serve and the three counts.
pub struct Fake(pub Handle);

impl Source for Fake {
    fn changed(&self) -> bool {
        std::mem::take(&mut self.0.borrow_mut().changed)
    }

    fn refresh(&self, shell: &mut ShellState) -> Status {
        let mut s = self.0.borrow_mut();
        s.refreshes += 1;
        s.log.push("refresh".into());
        shell.apply(Action::SetConnectionStatus(s.serve.connection_status()));
        shell.apply(Action::SetApprovalsPending(s.approvals));
        shell.apply(Action::SetSkillsNew(s.skills));
        shell.apply(Action::SetAutomationsOn(s.automations));
        Status {
            serve: s.serve.clone(),
            skills_unknown: s.skills == Badge::Unknown,
            actionable: s.actionable,
        }
    }

    fn owner_action(&self, action: OwnerAction) {
        let mut s = self.0.borrow_mut();
        s.log.push(format!("owner_action {action:?}"));
        s.owner_actions.push(action);
    }

    fn open_tasks(&self) -> Vec<String> {
        self.0.borrow().tasks.iter().map(|t| t.0.clone()).collect()
    }

    fn task_view(&self, session: &str) -> Option<TaskView> {
        let s = self.0.borrow();
        s.tasks.iter().find(|t| t.0 == session)?.1.clone()
    }

    fn close_task(&self, session: &str) {
        let mut s = self.0.borrow_mut();
        s.log.push(format!("close_task {session}"));
        s.closed.push(session.to_owned());
    }

    fn task_call(&self, session: &str, call: TaskCall) -> Result<(), TaskRefused> {
        let mut s = self.0.borrow_mut();
        s.log.push(format!("task_call {session}"));
        s.task_calls.push(format!("{session} {call:?}"));
        Ok(())
    }

    fn new_task(&self, folder: Option<&str>) {
        let mut s = self.0.borrow_mut();
        s.log.push("new_task".into());
        s.new_tasks.push(folder.map(str::to_owned));
    }

    fn open_task(&self, session: &str) -> Option<StartProblem> {
        let mut s = self.0.borrow_mut();
        s.log.push(format!("open_task {session}"));
        s.opens.push(session.to_owned());
        s.open_answer
    }

    fn new_task_problem(&self) -> Option<StartProblem> {
        self.0.borrow().new_task_answer
    }
}

impl Live for Fake {
    fn set_wake(&self, wake: Wake) -> bool {
        let mut s = self.0.borrow_mut();
        s.log.push("set_wake".into());
        s.wake.replace(wake).is_none()
    }

    fn quit(self: Box<Self>) -> String {
        self.0.borrow_mut().log.push("quit".into());
        "fake report".into()
    }
}

/// The shell the app boots with: one real folder, `/w/Invoices`.
pub fn boot_shell() -> ShellState {
    Boot::from_parts(
        "/w/Invoices".into(),
        None,
        Some("/home/me".into()),
        Path::new("/tmp"),
        7,
    )
    .shell()
}

/// A double in a fresh slot, and the handle to script and read it.
pub fn installed() -> (Handle, Rc<Slot>) {
    let handle: Handle = Rc::new(RefCell::new(Inner::new()));
    let slot = Slot::new();
    slot.install(Box::new(Fake(Rc::clone(&handle))));
    (handle, slot)
}

/// A host on a double, with a clock that reads `*clock`.
pub fn host() -> (LiveHost, Handle, Rc<std::cell::Cell<u64>>) {
    let (handle, slot) = installed();
    let clock = Rc::new(std::cell::Cell::new(1_700_000_000_000));
    let read = Rc::clone(&clock);
    let host = LiveHost::new(boot_shell(), slot).with_clock(Box::new(move || read.get()));
    (host, handle, clock)
}

pub fn running() -> ServeState {
    ServeState::Running {
        version: "1.2".into(),
    }
}

/// A task view the way the driver's would read for a task in `phase`.
pub fn task_view(phase: Phase, title: Option<&str>, link: LinkState) -> TaskView {
    let mut status = status_row(&Transcript::default(), &Run::default(), false, true);
    status.phase = phase;
    status.started = true;
    TaskView {
        status,
        link,
        parked: false,
        loading: false,
        history_complete: true,
        rows: Vec::new(),
        active: Vec::new(),
        title: title.map(str::to_owned),
        window: Visible {
            start: 0,
            end: 0,
            before: 0.0,
            after: 0.0,
        },
        total_rows: 0,
        approvals: Vec::new(),
        deciding: Vec::new(),
        undecidable: Vec::new(),
        last_send_uncertain: false,
        ignored: 0,
        approvals_stale: false,
        draft: String::new(),
        owner_rows: 0,
        driver: 1,
    }
}
