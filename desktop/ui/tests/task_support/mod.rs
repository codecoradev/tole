//! Helpers of the task page's tests: a shell around tasks read from scripts,
//! a host loop that answers the page's calls the way a driver does, and
//! readers for where the toolkit put an element. Each test file includes it
//! with `mod common; mod task_support;`.
#![allow(dead_code)]

use rune::{ElementInfo, Ime, Key, KeyEvent, Mods, Runtime};
use tole_desktop_model::task::{TaskCall, TaskView};
use tole_desktop_model::ShellState;
use tole_rune_ui::fixtures::sampled;
use tole_rune_ui::task::{keys, OpenTask, TaskPage, TaskSim};
use tole_rune_ui::ShellModel;

use crate::common::{runtime, settle, App};

pub const ID: &str = "t-1";

/// A shell showing the tasks read by `tasks`, the first of which is shown.
pub fn shell_of(tasks: Vec<(&str, TaskSim)>) -> ShellModel {
    let mut m = sampled(ShellState::placeholder());
    let shown = tasks.first().map(|(id, _)| (*id).to_owned());
    let tasks = tasks
        .into_iter()
        .map(|(id, s)| (id.to_owned(), s))
        .collect();
    m.task.preview(tasks, shown.as_deref());
    m
}

/// A shell showing one task read by `sim`, whose calls a simulation answers.
pub fn shell_one(sim: TaskSim) -> ShellModel {
    shell_of(vec![(ID, sim)])
}

/// A shell whose tasks a host drives: calls are recorded, not answered.
pub fn host_shell(tasks: &[(&str, &TaskSim)]) -> ShellModel {
    let mut m = sampled(ShellState::placeholder());
    let open = tasks
        .iter()
        .map(|(id, _)| OpenTask {
            id: (*id).to_owned(),
            title: None,
        })
        .collect();
    m.task.set_open(open);
    for (id, sim) in tasks {
        m.task.set_view(id, sim.view());
    }
    m
}

pub fn page(rt: &Runtime<App>) -> &TaskPage {
    &rt.state.shell.task
}

pub fn view(rt: &Runtime<App>, id: &str) -> TaskView {
    page(rt).view(id).expect("a view").clone()
}

pub fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

pub fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    element(rt, key)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

/// The keys of the elements whose key starts with `prefix`.
pub fn keyed(rt: &Runtime<App>, prefix: &str) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with(prefix))
        .collect()
}

/// How far the list of `id` is scrolled, from where its viewport and content are.
pub fn offset(rt: &Runtime<App>, id: &str) -> f32 {
    let viewport = rect(rt, &keys::transcript(id));
    let content = rect(rt, &keys::content(id));
    viewport[1] - content[1]
}

/// How far the list of `id` can be scrolled.
pub fn max_offset(rt: &Runtime<App>, id: &str) -> f32 {
    let viewport = rect(rt, &keys::transcript(id));
    let content = rect(rt, &keys::content(id));
    (content[3] - viewport[3]).max(0.0)
}

/// A shell in a settled runtime.
pub fn open(shell: ShellModel) -> Runtime<App> {
    let mut rt = runtime(shell);
    settle(&mut rt);
    rt
}

/// Answers the calls the page made for `id`, as a driver does, until it has
/// none: the viewport and the heights go to the simulation, its new view comes
/// back. For a page whose calls are recorded and not answered. Every call that
/// was made, in order.
pub fn drive(rt: &mut Runtime<App>, id: &str, sim: &mut TaskSim) -> Vec<TaskCall> {
    let mut all = Vec::new();
    for _ in 0..12 {
        let calls = rt.state.shell.task.take_calls();
        if calls.is_empty() {
            return all;
        }
        for (call_id, call) in calls {
            assert_eq!(call_id, id);
            sim.apply(&call);
            all.push(call);
        }
        rt.state.shell.task.set_view(id, sim.view());
        rt.invalidate();
        settle(rt);
    }
    all
}

/// Typed text, as the keyboard makes it.
pub fn type_text(rt: &mut Runtime<App>, text: &str) {
    rt.key(KeyEvent {
        key: Key::Text(text.to_owned()),
        mods: Mods::default(),
    });
    settle(rt);
}

pub fn enter(rt: &mut Runtime<App>, shift: bool) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    settle(rt);
}

pub fn preedit(rt: &mut Runtime<App>, text: &str) {
    rt.ime(Ime::Preedit(text.to_owned(), None, Vec::new()));
    settle(rt);
}
