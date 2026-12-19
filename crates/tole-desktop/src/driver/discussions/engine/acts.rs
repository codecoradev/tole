//! The owner's calls: estimate, start, stop and resume. Queued in order, run
//! one at a time, each sent once; the answer decides what the view says.

use tole_desktop_model::discussions::{
    ActionKind, ActionSlot, CallResult, EstimateSlot, StartSlot,
};

use super::{Act, Acted, CallId, Effect, Engine, Out, QUEUE_MAX};

impl Engine {
    /// A press. Marks the view's slot (asking, starting, working) and queues
    /// the call. A start, stop or resume that is already queued or out for the
    /// same id (or, with no id, the same request) is dropped: one press is one
    /// send, whatever the caller does.
    pub(super) fn enqueue(&mut self, act: Act) -> bool {
        let twin = |other: &Act| match (&act, other) {
            (Act::Start(a), Act::Start(b)) => a == b || (a.id.is_some() && a.id == b.id),
            (Act::Stop(a), Act::Stop(b)) | (Act::Resume(a), Act::Resume(b)) => a == b,
            _ => false,
        };
        let out = self.acting.as_ref().map(|(_, a)| a);
        if self.queue.iter().chain(out).any(twin) {
            return false;
        }
        if self.queue.len() >= QUEUE_MAX {
            return self.apply_acted(unanswered(act));
        }
        let mut shared = self.store.lock();
        match &act {
            Act::Estimate(r) => shared.view.estimate = EstimateSlot::Asking(r.clone()),
            Act::Start(r) => shared.view.start = StartSlot::Starting(r.clone()),
            Act::Stop(id) => {
                shared.view.action = ActionSlot::Working(ActionKind::Stop, id.clone());
            }
            Act::Resume(id) => {
                shared.view.action = ActionSlot::Working(ActionKind::Resume, id.clone());
            }
        }
        drop(shared);
        self.queue.push_back(act);
        true
    }

    /// Send the next queued call when none is out.
    pub(super) fn begin_act(&mut self, out: &mut Out) -> bool {
        if self.acting.is_some() {
            return false;
        }
        let Some(act) = self.queue.pop_front() else {
            return false;
        };
        let Some(id) = self.calls.next() else {
            // The counter is spent (never in practice): say so, send nothing.
            return self.apply_acted(unanswered(act));
        };
        self.acting = Some((id, act.clone()));
        out.effects.push(Effect::Act(id, act));
        false
    }

    pub(super) fn acted(&mut self, id: CallId, acted: Acted) -> bool {
        match &self.acting {
            Some((call, _)) if *call == id => self.acting = None,
            _ => return false,
        }
        self.apply_acted(acted)
    }

    fn apply_acted(&mut self, acted: Acted) -> bool {
        let mut shared = self.store.lock();
        let mut changed_discussion = None;
        match acted {
            Acted::Estimated(request, result) => {
                shared.view.estimate = EstimateSlot::answered(request, result);
                return true;
            }
            Acted::Started(request, result) => {
                shared.view.start_answered(request, result);
            }
            Acted::Stopped(id, result) => {
                shared
                    .view
                    .action_answered(ActionKind::Stop, id.clone(), result);
                changed_discussion = Some(id);
            }
            Acted::Resumed(id, result) => {
                shared
                    .view
                    .action_answered(ActionKind::Resume, id.clone(), result);
                changed_discussion = Some(id);
            }
        }
        drop(shared);
        if let Some(id) = &changed_discussion {
            if self.followed.as_ref() == Some(id) {
                self.detail.redo();
            }
            // A probe sent before this answer may have read before the change:
            // its answer is dropped (it still holds the one probe slot until
            // it comes) and this discussion is read first.
            self.distrust_probe();
            self.probes.retain(|p| p != id);
            self.probes.push_front(id.clone());
        }
        // Whatever the answer was, the serve may have changed: the list is due
        // at once, and a read that is out may have read before it.
        self.list.redo();
        self.fill = true;
        true
    }
}

/// The answer of an action that was never sent: no answer, the careful word.
fn unanswered(act: Act) -> Acted {
    match act {
        Act::Estimate(r) => Acted::Estimated(r, CallResult::Unreachable),
        Act::Start(r) => Acted::Started(r, CallResult::Unreachable),
        Act::Stop(id) => Acted::Stopped(id, CallResult::Unreachable),
        Act::Resume(id) => Acted::Resumed(id, CallResult::Unreachable),
    }
}
