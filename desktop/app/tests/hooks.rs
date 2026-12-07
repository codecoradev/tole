//! The seam of the pages: one test per hook (the defaults leave the model alone,
//! an override is called as documented and reaches the app), and the order.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{host, running, Handle};
use tole_desktop::ui::TaskCall;
use tole_desktop_model::task::PanelUsage;
use tole_desktop_model::{Action, Badge, IndexGroups, ListNote};
use tole_rune_app::hooks::{Frame, NoPages, PageHooks};
use tole_rune_app::host::LiveHost;
use tole_rune_ui::Host;

type Calls = Rc<RefCell<Vec<String>>>;

/// A page's hook: records that it ran and with which `changed`, then does what
/// `act` says with the frame (read the app, write the model, call the app).
struct Probe {
    calls: Calls,
    act: fn(&str, &mut Frame<'_>),
    groups: Option<Option<IndexGroups>>,
    usage: Option<Option<PanelUsage>>,
}

impl Probe {
    fn new(calls: &Calls, act: fn(&str, &mut Frame<'_>)) -> Probe {
        Probe {
            calls: Rc::clone(calls),
            act,
            groups: None,
            usage: None,
        }
    }

    fn note(&self, page: &str, frame: &mut Frame<'_>) {
        self.calls
            .borrow_mut()
            .push(format!("{page} changed={}", frame.changed));
        (self.act)(page, frame);
    }
}

impl PageHooks for Probe {
    fn approvals(&mut self, frame: &mut Frame<'_>) {
        self.note("approvals", frame);
    }
    fn automations(&mut self, frame: &mut Frame<'_>) {
        self.note("automations", frame);
    }
    fn skills(&mut self, frame: &mut Frame<'_>) {
        self.note("skills", frame);
    }
    fn tasks(&mut self, frame: &mut Frame<'_>) {
        self.note("tasks", frame);
    }
    fn groups(&mut self, frame: &mut Frame<'_>) -> Option<IndexGroups> {
        self.calls
            .borrow_mut()
            .push(format!("groups changed={}", frame.changed));
        match &self.groups {
            Some(own) => own.clone(),
            None => None,
        }
    }
    fn usage(&mut self, frame: &mut Frame<'_>) -> Option<PanelUsage> {
        self.calls
            .borrow_mut()
            .push(format!("usage changed={}", frame.changed));
        self.usage.flatten()
    }
}

fn nothing(_: &str, _: &mut Frame<'_>) {}

fn with(probe: Probe) -> (LiveHost, Handle) {
    let (host, app, _) = host();
    (host.with_pages(Box::new(probe)), app)
}

fn calls() -> Calls {
    Rc::default()
}

fn count(calls: &Calls, what: &str) -> usize {
    calls.borrow().iter().filter(|c| c.as_str() == what).count()
}

#[test]
fn the_approvals_hook_runs_every_pump_reads_the_app_writes_the_model_and_calls_the_app() {
    let log = calls();
    let (mut host, app) = with(Probe::new(&log, |page, f| {
        if page != "approvals" {
            return;
        }
        // In: the page's model value from what the app says.
        f.shell
            .state
            .apply(Action::SetApprovalsPending(Badge::Count(9)));
        // Out: a call to the app (the double is told to have no approvals
        // driver below).
        assert!(f
            .source
            .approvals_call(tole_desktop::ui::approvals::ApprovalsCall::Select(None))
            .is_err());
    }));
    app.borrow_mut().queue_refuse = Some(tole_desktop::ui::approvals::ApprovalsRefused::NoServe);
    host.pump();
    host.pump();
    assert_eq!(count(&log, "approvals changed=true"), 1, "the first pump");
    assert_eq!(count(&log, "approvals changed=false"), 1, "every pump");
    assert_eq!(host.shell().state.approvals_pending, Badge::Count(9));
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(count(&log, "approvals changed=true"), 2);
}

#[test]
fn the_automations_hook_runs_every_pump_and_can_write_the_model() {
    let log = calls();
    let (mut host, _app) = with(Probe::new(&log, |page, f| {
        if page != "automations" {
            return;
        }
        f.shell
            .state
            .apply(Action::SetAutomationsOn(Badge::Count(4)));
        let _ = f
            .source
            .automations_call(tole_desktop::ui::automations::AutomationsCall::DismissNotice);
    }));
    host.pump();
    host.pump();
    assert_eq!(count(&log, "automations changed=true"), 1);
    assert_eq!(count(&log, "automations changed=false"), 1);
    assert_eq!(host.shell().state.automations_on, Badge::Count(4));
}

#[test]
fn the_skills_hook_runs_every_pump_and_can_ask_for_a_refresh() {
    let log = calls();
    let (mut host, _app) = with(Probe::new(&log, |page, f| {
        if page != "skills" {
            return;
        }
        f.source.refresh_skills();
        assert!(f.source.skills_page().is_none(), "the double has no page");
        f.shell.state.apply(Action::SetSkillsNew(Badge::Count(3)));
    }));
    host.pump();
    host.pump();
    assert_eq!(count(&log, "skills changed=true"), 1);
    assert_eq!(count(&log, "skills changed=false"), 1);
    assert_eq!(host.shell().state.skills_new, Badge::Count(3));
}

#[test]
fn the_tasks_hook_reads_the_open_tasks_and_sends_the_owners_commands_and_closes() {
    let log = calls();
    let (mut host, app) = with(Probe::new(&log, |page, f| {
        let open = f.source.open_tasks();
        if let (true, Some(first)) = (page == "tasks", open.first()) {
            assert_eq!(f.source.task_call(first, TaskCall::Stop), Ok(()));
            f.source.close_task(first);
        }
    }));
    app.borrow_mut().tasks = vec![("s1".into(), None)];
    host.pump();
    assert_eq!(count(&log, "tasks changed=true"), 1);
    assert_eq!(app.borrow().task_calls, ["s1 Stop"]);
    assert_eq!(app.borrow().closed, ["s1"]);
    host.pump();
    assert_eq!(count(&log, "tasks changed=false"), 1, "every pump");
    assert_eq!(app.borrow().task_calls.len(), 2);
}

#[test]
fn the_groups_hook_replaces_the_sidebar_list_and_runs_only_on_a_change() {
    let log = calls();
    let mut probe = Probe::new(&log, nothing);
    probe.groups = Some(Some(IndexGroups {
        groups: Vec::new(),
        note: Some(ListNote::Partial),
    }));
    let (mut host, app) = with(probe);
    host.pump();
    assert_eq!(host.shell().groups, Some(Vec::new()), "the hook's answer");
    assert_eq!(
        host.shell().list_note,
        Some(ListNote::Partial),
        "and its note, with it"
    );
    host.pump();
    host.pump();
    assert_eq!(count(&log, "groups changed=true"), 1);
    assert_eq!(
        count(&log, "groups changed=false"),
        0,
        "not asked without a change"
    );
    app.borrow_mut().changed = true;
    host.pump();
    assert_eq!(count(&log, "groups changed=true"), 2);

    // The default: unknown until the serve is ready, and still unknown with no
    // task open (no index was read: not "no tasks").
    let (mut host, app, _) = common::host();
    host.pump();
    assert!(host.shell().groups.is_none());
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        a.changed = true;
    }
    host.pump();
    assert!(host.shell().groups.is_none());
    assert_eq!(host.shell().list_note, None);
    // With a task open: that task alone, and the note says so.
    {
        let mut a = app.borrow_mut();
        a.tasks = vec![("t1".into(), None)];
        a.changed = true;
    }
    host.pump();
    assert!(host.shell().groups.is_some());
    assert_eq!(host.shell().list_note, Some(ListNote::OnlyOpen));
}

#[test]
fn the_usage_hook_feeds_the_gauge_and_unknown_is_the_default() {
    let log = calls();
    let mut probe = Probe::new(&log, nothing);
    probe.usage = Some(Some(PanelUsage {
        prompt_tokens: Some(10),
        completion_tokens: Some(5),
        context_permille: Some(480),
        cost_micros: None,
    }));
    let (mut host, _app) = with(probe);
    host.pump();
    let usage = host.shell().usage.expect("the hook's answer");
    assert_eq!(usage.context_text().as_deref(), Some("Context 48%"));
    assert_eq!(count(&log, "usage changed=true"), 1);

    let (mut host, _app, _) = common::host();
    host.pump();
    assert!(
        host.shell().usage.is_none(),
        "no gauge, never a gauge at zero"
    );
}

#[test]
fn with_no_page_connected_the_hooks_change_nothing() {
    let (mut host, app, _) = common::host();
    host.pump();
    let before = format!("{:?}", host.shell());
    let asked = app.borrow().log.clone();
    host.pump();
    host.pump();
    assert_eq!(format!("{:?}", host.shell()), before);
    assert_eq!(app.borrow().log, asked, "no call reached the app");
    // `NoPages` is the host's default and does the same when named.
    let (host, _app, _) = common::host();
    let mut named = host.with_pages(Box::new(NoPages));
    named.pump();
    assert_eq!(format!("{:?}", named.shell()), before);
}

#[test]
fn the_hooks_run_after_the_refresh_in_the_order_of_the_pages() {
    let log = calls();
    let order = Rc::clone(&log);
    let (mut host, app) = with(Probe::new(&log, |_, _| {}));
    host.pump();
    let seen = order.borrow().clone();
    assert_eq!(
        seen,
        [
            "groups changed=true",
            "approvals changed=true",
            "automations changed=true",
            "skills changed=true",
            "tasks changed=true",
            "usage changed=true",
        ]
    );
    // The refresh of the shell came first of all.
    assert_eq!(app.borrow().log[0], "refresh");
}

#[test]
fn a_hook_that_changed_the_model_on_a_quiet_pump_makes_the_window_draw() {
    let log = calls();
    let (mut host, _app) = with(Probe::new(&log, |page, f| {
        if page == "automations" && !f.changed {
            f.dirty = true;
        }
    }));
    assert!(host.pump().dirty, "the first look draws");
    assert!(
        host.pump().dirty,
        "a hook said it changed something, on a pump with no change"
    );
    // The same pump with hooks that say nothing is quiet.
    let (mut quiet, _app) = with(Probe::new(&calls(), nothing));
    quiet.pump();
    assert!(!quiet.pump().dirty);
}

#[test]
fn the_hooks_are_given_the_hosts_clock() {
    let seen: Rc<RefCell<Vec<u64>>> = Rc::default();
    struct Clocked(Rc<RefCell<Vec<u64>>>);
    impl PageHooks for Clocked {
        fn approvals(&mut self, frame: &mut Frame<'_>) {
            self.0.borrow_mut().push(frame.now_ms);
        }
    }
    let (host, _app, clock) = host();
    let mut host = host.with_pages(Box::new(Clocked(Rc::clone(&seen))));
    host.pump();
    clock.set(clock.get() + 90_000);
    host.pump();
    let seen = seen.borrow();
    assert_eq!(seen.as_slice(), [common::NOW, common::NOW + 90_000]);
}
