//! What the toolkit laid out for a task's list (the viewport, the content, a
//! row's height) and the calls a frame of the list makes for the driver.

use tole_desktop_model::task::TaskCall;

use super::{Settle, TaskPage};

impl TaskPage {
    /// The scrolling viewport of `id` was laid out.
    pub fn viewport_laid(&mut self, id: &str, rect: [f32; 4]) -> Settle {
        match self.panes.get_mut(id) {
            Some(pane) => pane.measured.viewport = Some(rect),
            None => return Settle::default(),
        }
        self.settle(id)
    }

    /// The content of the list of `id` was laid out: it moves with a scroll.
    pub fn content_laid(&mut self, id: &str, rect: [f32; 4]) -> Settle {
        match self.panes.get_mut(id) {
            Some(pane) => pane.measured.content = Some(rect),
            None => return Settle::default(),
        }
        self.settle(id)
    }

    /// Row `row` of `id` was laid out `height` tall.
    pub fn row_laid(&mut self, id: &str, row: usize, height: f32) -> Settle {
        let Some(pane) = self.panes.get_mut(id) else {
            return Settle::default();
        };
        if pane.measured.heights.insert(row, height) == Some(height) {
            return Settle::default();
        }
        self.settle(id)
    }

    /// A frame of the list of `id`: the model's [`Pane`] says how to move the
    /// list and which calls to make (see `TaskPane::frame`). A frame made of
    /// what the last one was says nothing.
    pub fn settle(&mut self, id: &str) -> Settle {
        let Some(pane) = self.panes.get_mut(id) else {
            return Settle::default();
        };
        let (mut out, calls) = pane.frame();
        for call in calls {
            // A simulated task answers at once: its view changing is the one
            // thing in a frame of the list that needs the view built again (a
            // host's answer comes later and has its own rebuild).
            out.changed |= self.push(id, call);
        }
        out
    }

    /// A call for the driver of `id`: answered at once by a simulated task,
    /// otherwise kept for the host.
    /// Whether a simulated task's view changed by it.
    pub(super) fn push(&mut self, id: &str, call: TaskCall) -> bool {
        match self.sims.get_mut(id) {
            Some(sim) => {
                sim.apply(&call);
                let view = sim.view();
                let changed = self.panes.get(id).is_none_or(|p| p.view != view);
                self.set_view(id, view);
                changed
            }
            None => {
                self.calls.push((id.to_owned(), call));
                false
            }
        }
    }
}
