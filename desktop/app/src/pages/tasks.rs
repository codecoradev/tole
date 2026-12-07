//! The task page: the open tasks and the view of each in, the page's calls and
//! closed tabs out.
//!
//! **In**, on every change of the app: the tasks open now (`Source::open_tasks`,
//! with the title of each from its view) go to `ShellModel::set_open_tasks`
//! (never to the page directly: that also settles the Approvals page's line
//! about a refused press against what is shown now), then the view of each,
//! turned into the model's ([`model_view`]), to `TaskPage::set_view`. A task
//! with no view (its driver is being made again) keeps the one it had: a call
//! to it is refused, which the page words itself, and the notice above says the
//! serve is not connected. A past task the app is making live has no driver
//! until the serve has answered: its view is the model's `TaskView::resuming`,
//! and once it has a driver the model's `with_resume` puts the answer on the
//! driver's view (`Source::task_resume`: nothing to say, or why the history is
//! all there is). The words are the model's; nothing here chooses them.
//!
//! **Out**, on every pump (and again after a read, which can make a call): the calls the page made (`Source::task_call`: the
//! viewport and the heights of the list, a fold, a prompt, a note, Stop) and the
//! tabs the owner closed (`Source::close_task`). A call the app refuses is told
//! to the page (`TaskPage::call_refused`): a prompt or a note that was refused
//! gives its words back to the box, and any other call leaves the page alone.
//! A task row pressed on the sidebar is opened by the host (`LiveHost::pump`),
//! and the task shows here once the app lists it.

use tole_desktop_model::task::TaskView;
use tole_rune_ui::task::OpenTask;

use super::task_view::model_view;
use crate::hooks::Frame;

/// What the page keeps between two pumps: nothing, the app is the authority.
#[derive(Debug, Default)]
pub struct Tasks;

impl Tasks {
    /// Both directions, once per pump.
    pub fn run(&mut self, f: &mut Frame<'_>) {
        Self::out(f);
        if f.changed {
            Self::read(f);
            // A read can make a call (the first message of a task a start
            // made is sent as soon as its view says it can take it): it goes
            // out on this pump, not the next, which nothing may wake.
            Self::out(f);
        }
    }

    fn out(f: &mut Frame<'_>) {
        for (id, call) in f.shell.task.take_calls() {
            if f.source.task_call(&id, call.clone()).is_err() {
                f.shell.task.call_refused(&id, &call);
                f.dirty = true;
            }
        }
        for id in f.shell.task.take_closed() {
            f.source.close_task(&id);
        }
    }

    fn read(f: &mut Frame<'_>) {
        let ids = f.source.open_tasks();
        let views: Vec<(String, Option<TaskView>)> = ids
            .into_iter()
            .map(|id| {
                let resume = f.source.task_resume(&id);
                let view = match f.source.task_view(&id) {
                    Some(v) => Some(model_view(&v).with_resume(resume)),
                    // A past task the serve is still asked to make live has no
                    // driver yet: the page says so instead of "Ready".
                    None if resume.is_resuming() => Some(TaskView::resuming(false)),
                    None => None,
                };
                (id, view)
            })
            .collect();
        let open = views
            .iter()
            .map(|(id, view)| OpenTask {
                id: id.clone(),
                title: view.as_ref().and_then(|v| v.title.clone()),
            })
            .collect();
        f.shell.set_open_tasks(open);
        for (id, view) in views {
            if let Some(view) = view {
                f.shell.task.set_view(&id, view);
            }
        }
    }
}
