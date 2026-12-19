//! A double of the app behind the window, and a few helpers. Each test file
//! includes this with `mod common;`, so an item one file does not use is not
//! dead code.
#![allow(dead_code)]

pub mod discussions;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use tole_desktop::app::Boot;
use tole_desktop::backend::TaskRefused;
use tole_desktop::driver::approvals::ApprovalsView;
use tole_desktop::driver::automations::AutomationsView;
use tole_desktop::driver::task::{LinkState, TaskView};
use tole_desktop::ui::approvals::{ApprovalsCall, ApprovalsRefused};
use tole_desktop::ui::automations::{AutomationsCall, AutomationsRefused};
use tole_desktop::ui::{Source, Status, TaskCall};
use tole_desktop_model::approvals::{
    ActionSummary, ApprovalRequest, ApprovalsAction, ApprovalsState, Decision, FetchId, Scope, Tab,
};
use tole_desktop_model::discussions::{DiscussionsCall, DiscussionsRefused, DiscussionsView};
use tole_desktop_model::is_hidden_char;
use tole_desktop_model::settings::SettingsFeed;
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::task::{status_row, Phase, Resume, Run, Transcript, Visible};
use tole_desktop_model::{
    Action, Badge, OpenOutcome, OwnerAction, Section, ServeState, SessionIndex, ShellState,
    SkillsPane,
};
use tole_rune_app::host::LiveHost;
use tole_rune_app::live::{Live, Slot, Wake};
use tole_rune_app::pages::Pages;
use tole_rune_ui::Host;

/// The host's clock at the start of a test.
pub const NOW: u64 = 1_700_000_000_000;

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
    /// The ids the serve gives to the tasks that are started, first first: each
    /// `new_task` takes one (none left: the serve makes no task, as when it
    /// answers an error and says so through `new_task_answer`).
    pub new_ids: Vec<String>,
    /// A task started waits here until the test calls `finish_new_task`, as a
    /// serve that has not answered yet (`false`: it is open at once).
    pub new_task_slow: bool,
    pub new_task_held: Vec<String>,
    /// `open_task` adds the task to the open list, as the app does (the cap
    /// below is then the app's own), and wakes the loop.
    pub open_adds: bool,
    /// The most tasks `open_task` lets open when it adds them.
    pub open_cap: usize,
    // What it was asked, in order.
    pub log: Vec<String>,
    pub owner_actions: Vec<OwnerAction>,
    pub new_tasks: Vec<Option<String>>,
    pub opens: Vec<String>,
    pub closed: Vec<String>,
    pub task_calls: Vec<String>,
    /// How many times a view of a task was built (`Source::task_view`): the
    /// real driver builds the whole view every time.
    pub task_view_reads: usize,
    pub refreshes: usize,
    /// How many times a driver's page was asked for (`session_index`,
    /// `approvals`, `automations`, `skills_page`): what a quiet pump must not do.
    pub driver_reads: usize,
    pub wake: Option<Wake>,
    // The pages: what the drivers say and what the host asked of them.
    /// The approvals driver's queue (`Source::approvals_state`), and the
    /// counts its view carries.
    pub queue: ApprovalsState,
    pub queue_failures: u32,
    pub queue_parked: Vec<String>,
    /// What `approvals_call` answers (`None`: taken).
    pub queue_refuse: Option<ApprovalsRefused>,
    pub queue_calls: Vec<ApprovalsCall>,
    /// The automations driver's view.
    pub auto: AutomationsView,
    /// The discussions driver (see `discussions`).
    pub disc: discussions::Disc,
    /// The index driver's list (`Source::session_index`).
    pub index: SessionIndex,
    pub auto_refuse: Option<AutomationsRefused>,
    pub auto_calls: Vec<AutomationsCall>,
    /// The skills driver's page (`None`: the source has no such page).
    pub skills_pane: Option<SkillsPane>,
    pub skills_refreshes: usize,
    /// What the settings reads last said, and how many reads were asked for.
    pub settings_feed: SettingsFeed,
    pub settings_refreshes: usize,
    /// What `task_call` answers (`None`: taken).
    pub task_refuse: Option<TaskRefused>,
    pub task_log: Vec<(String, TaskCall)>,
    /// `close_task` also drops the task from the open list, as the backend does.
    pub close_removes: bool,
    /// The sessions `open_task` asked the serve to resume, as the app does for a
    /// row that is listed, not live and newly opened (`open_adds`).
    pub resumes: Vec<String>,
    /// What `task_resume` answers, by session (none listed: nothing to say).
    pub resume_states: Vec<(String, Resume)>,
    /// The folders "Open the folder" was asked to show, as paths, in order.
    pub folders_opened: Vec<String>,
    /// What the opener double answers.
    /// (`None`: nothing yet, as a disk that does not answer).
    pub open_folder_answer: Option<OpenOutcome>,
    /// The tickets it has not answered.
    pub open_folder_held: Vec<u64>,
}

pub type Handle = Rc<RefCell<Inner>>;

impl Inner {
    /// The serve answered a task that was waiting: it is open, with `view`
    /// (`None`: its driver is not up yet), and the app says something changed.
    pub fn finish_new_task(&mut self, view: Option<TaskView>) {
        let id = self.new_task_held.remove(0);
        self.tasks.push((id, view));
        self.changed = true;
    }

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
            new_ids: Vec::new(),
            new_task_slow: false,
            new_task_held: Vec::new(),
            open_adds: false,
            open_cap: 3,
            log: Vec::new(),
            owner_actions: Vec::new(),
            new_tasks: Vec::new(),
            opens: Vec::new(),
            closed: Vec::new(),
            task_calls: Vec::new(),
            task_view_reads: 0,
            refreshes: 0,
            driver_reads: 0,
            wake: None,
            queue: ApprovalsState::new(),
            queue_failures: 0,
            queue_parked: Vec::new(),
            queue_refuse: None,
            queue_calls: Vec::new(),
            auto: AutomationsView::not_loaded(),
            disc: discussions::Disc::default(),
            index: SessionIndex::unknown(),
            auto_refuse: None,
            auto_calls: Vec::new(),
            skills_pane: None,
            skills_refreshes: 0,
            settings_feed: SettingsFeed::default(),
            settings_refreshes: 0,
            task_refuse: None,
            task_log: Vec::new(),
            close_removes: false,
            resumes: Vec::new(),
            resume_states: Vec::new(),
            folders_opened: Vec::new(),
            open_folder_answer: Some(OpenOutcome::Opened),
            open_folder_held: Vec::new(),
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
        shell.apply(Action::SetDiscussionsNeedYou(s.disc.view.list.needs_you()));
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
        let mut s = self.0.borrow_mut();
        s.task_view_reads += 1;
        s.tasks.iter().find(|t| t.0 == session)?.1.clone()
    }

    fn close_task(&self, session: &str) {
        let mut s = self.0.borrow_mut();
        s.log.push(format!("close_task {session}"));
        s.closed.push(session.to_owned());
        if s.close_removes {
            s.tasks.retain(|t| t.0 != session);
            s.resume_states.retain(|t| t.0 != session);
        }
    }

    fn task_call(&self, session: &str, call: TaskCall) -> Result<(), TaskRefused> {
        let mut s = self.0.borrow_mut();
        s.log.push(format!("task_call {session}"));
        s.task_calls.push(format!("{session} {call:?}"));
        s.task_log.push((session.to_owned(), call));
        s.task_refuse.map_or(Ok(()), Err)
    }

    fn approvals(&self) -> ApprovalsView {
        let mut s = self.0.borrow_mut();
        s.driver_reads += 1;
        ApprovalsView::preview(&s.queue, NOW, s.queue_failures, s.queue_parked.clone())
    }

    fn approvals_state(&self) -> ApprovalsState {
        self.0.borrow().queue.clone()
    }

    fn approvals_call(&self, call: ApprovalsCall) -> Result<(), ApprovalsRefused> {
        let mut s = self.0.borrow_mut();
        s.log.push("approvals_call".into());
        s.queue_calls.push(call);
        s.queue_refuse.map_or(Ok(()), Err)
    }

    fn automations(&self) -> AutomationsView {
        let mut s = self.0.borrow_mut();
        s.driver_reads += 1;
        s.auto.clone()
    }

    fn automations_call(&self, call: AutomationsCall) -> Result<(), AutomationsRefused> {
        let mut s = self.0.borrow_mut();
        s.log.push("automations_call".into());
        s.auto_calls.push(call);
        s.auto_refuse.map_or(Ok(()), Err)
    }

    fn discussions(&self) -> DiscussionsView {
        self.0.borrow().disc.view.clone()
    }

    fn discussions_call(&self, call: DiscussionsCall) -> Result<(), DiscussionsRefused> {
        let mut s = self.0.borrow_mut();
        s.log.push("discussions_call".into());
        s.disc.calls.push(call);
        s.disc.refuse.map_or(Ok(()), Err)
    }

    fn skills_page(&self) -> Option<SkillsPane> {
        let mut s = self.0.borrow_mut();
        s.driver_reads += 1;
        s.skills_pane.clone()
    }

    fn refresh_skills(&self) {
        let mut s = self.0.borrow_mut();
        s.log.push("refresh_skills".into());
        s.skills_refreshes += 1;
    }

    fn settings_read(&self) -> SettingsFeed {
        self.0.borrow().settings_feed.clone()
    }

    fn refresh_settings(&self) {
        let mut s = self.0.borrow_mut();
        s.log.push("refresh_settings".into());
        s.settings_refreshes += 1;
    }

    fn new_task(&self, folder: Option<&str>) {
        let mut s = self.0.borrow_mut();
        s.log.push("new_task".into());
        s.new_tasks.push(folder.map(str::to_owned));
        // The backend's own rule: three tasks open, nothing is asked of the serve.
        if s.tasks.len() >= 3 {
            s.new_task_answer = Some(StartProblem::TooMany { max: 3 });
            return;
        }
        if s.new_task_answer.is_none() && !s.new_ids.is_empty() {
            let id = s.new_ids.remove(0);
            if s.new_task_slow {
                s.new_task_held.push(id);
            } else {
                s.tasks.push((id, None));
                s.changed = true;
            }
        }
    }

    fn open_task(&self, session: &str) -> Option<StartProblem> {
        let mut s = self.0.borrow_mut();
        s.log.push(format!("open_task {session}"));
        s.opens.push(session.to_owned());
        if s.open_answer.is_some() || !s.open_adds {
            return s.open_answer;
        }
        if s.tasks.iter().any(|t| t.0 == session) {
            return None;
        }
        if s.tasks.len() >= s.open_cap {
            return Some(StartProblem::TooMany { max: s.open_cap });
        }
        s.tasks.push((session.to_owned(), None));
        // The app's rule (`SessionIndex::wants_resume`): a pressed row that is
        // listed and not live is asked of the serve once, when it opens, and the
        // task has no view until the serve has answered.
        if s.index.wants_resume(session) {
            s.resumes.push(session.to_owned());
            s.resume_states.push((session.to_owned(), Resume::Resuming));
        }
        s.changed = true;
        None
    }

    fn session_index(&self) -> SessionIndex {
        let mut s = self.0.borrow_mut();
        s.driver_reads += 1;
        s.index.clone()
    }

    fn task_resume(&self, session: &str) -> Resume {
        let s = self.0.borrow();
        let found = s.resume_states.iter().find(|t| t.0 == session);
        found.map_or(Resume::None, |t| t.1)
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
    let host = LiveHost::new(boot_shell(), slot)
        .with_clock(Box::new(move || read.get()))
        .with_opener(Box::new(FakeOpener(Rc::clone(&handle))));
    (host, handle, clock)
}

/// A host on a double with the pages connected, and the clock as in
/// [`host`]. The double starts with a ready serve.
pub fn paged() -> (LiveHost, Handle, Rc<std::cell::Cell<u64>>) {
    let (host, handle, clock) = host();
    handle.borrow_mut().serve = running();
    (host.with_pages(Box::new(Pages::new())), handle, clock)
}

/// A request that waits 900 s from `NOW`, in session `sess-1`.
pub fn request(id: &str) -> ApprovalRequest {
    let mut r = ApprovalRequest::new(id, "write_file", "pending");
    r.session_id = Some("sess-1".into());
    r.created_at_ms = Some(NOW);
    r.expires_in_secs = Some(900);
    r.summary = Some(ActionSummary {
        kind: "create_file".into(),
        target: format!("{id}.txt"),
        effect: "adds".into(),
        inside_workspace: true,
        target_truncated: false,
        preview: vec!["+ one".into()],
        preview_truncated: false,
    });
    r
}

/// A queue the driver knows: the whole list was read and `requests` wait.
pub fn known(requests: Vec<ApprovalRequest>) -> ApprovalsState {
    let mut q = ApprovalsState::new();
    q.apply(ApprovalsAction::FetchStarted(Scope::All, FetchId(1)));
    q.apply(ApprovalsAction::Snapshot(
        requests,
        Scope::All,
        FetchId(1),
        NOW,
    ));
    q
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
        panel: tole_desktop_model::task::PanelFeed::default(),
    }
}

mod helpers;
#[allow(unused_imports)]
pub use helpers::*;
