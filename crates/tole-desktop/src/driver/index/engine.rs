//! The decisions of the index driver, with no thread and no I/O.
//!
//! [`Engine::step`] takes one [`Input`] (an answer, a tick, an owner press) and
//! the two readings of time ([`Now`]), applies it to the state, and returns the
//! [`Effect`]s the loader must carry out. The rules are those of the skills
//! driver, for one route:
//!
//! - **First load.** At once, from `start`. Until it answers the list is
//!   unknown.
//! - **Refresh.** A slow timer ([`Config::refresh`](super::Config::refresh))
//!   from the last answer, and `Input::Refresh`: the call starts as soon as the
//!   pace allows, a call that is already out does not count, and any number of
//!   presses are one more call.
//! - **Pace.** At most one load a second. A failed load is retried after
//!   `Backoff` (1 s doubling to 30 s), never abandoned.
//! - **Failure.** A failed load takes the rows back: the list reads
//!   [`Unreachable`](tole_desktop_model::IndexLoad::Unreachable), never the
//!   list of before. A list the serve gave in part is
//!   [`Partial`](tole_desktop_model::IndexLoad::Partial) (the model's rule).
//! - **Age.** Rows read more than twice the refresh interval ago (a load that
//!   hangs, a timer that stalled) are taken back: a list that had rows reads
//!   unknown. A list that has none (unknown, or unreachable after a failed
//!   load) has nothing to take back and stays what it is.
//! - **Sleep.** The wall clock moving ahead of the monotonic one by more than a
//!   few seconds (the machine slept, the clock was corrected) is a loss: the
//!   rows may be hours old, so they go (the list reads unknown; an unreachable
//!   list has none and stays unreachable), the load that is out is dropped and
//!   a new one is wanted. The loader is told, and reads no further pages for
//!   a load that was dropped.
//!
//! While a load is out over rows that are shown, the rows stay and
//! [`Feed::loading`] is true. Deadlines are on the monotonic clock.

use std::sync::Arc;
use std::time::Duration;

use tole_client::Error;
use tole_desktop_model::{IndexRead, SessionIndex};

use super::store::Store;
use crate::driver::shared::lane::Lane;
use crate::driver::shared::thread::DriverInput;

pub(super) use crate::driver::shared::now::{millis, Now};

/// The worker wakes at least this often (a refresh, a backoff or the age of the
/// rows can fall due while the inbox is silent).
pub(super) const TICK_EVERY: Duration = Duration::from_secs(1);

/// A wall clock that moves further than the monotonic one by more than this
/// between two steps was suspended or corrected: what was loaded is lost.
const JUMP_GAP_MS: u64 = 5_000;

/// The identity of one load: only the answer of the latest is trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LoadId(u64);

impl LoadId {
    /// The number the loader checks against [`Store::trusts`] (never 0).
    pub(super) fn number(self) -> u64 {
        self.0
    }
}

/// What reaches the engine.
pub(super) enum Input {
    /// The answer of the load the engine asked for with this id.
    Loaded(LoadId, Result<IndexRead, Error>),
    /// The owner asked to load now.
    Refresh,
    /// The clock moved on (the worker also keeps its own time).
    Tick,
    /// Nothing to do: wakes the worker to look at its stop signal.
    Wake,
    /// A driver thread died by a panic outside any call: the driver ends.
    ThreadFailed,
}

impl DriverInput for Input {
    fn tick() -> Self {
        Input::Tick
    }
    fn wake() -> Self {
        Input::Wake
    }
    fn thread_failed() -> Self {
        Input::ThreadFailed
    }
}

/// What the loader must do for the engine.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Effect {
    /// Load the whole list and answer with [`Input::Loaded`] and this id.
    Load(LoadId),
}

#[derive(Default)]
pub(super) struct Out {
    /// Something the view shows changed.
    pub changed: bool,
    pub effects: Vec<Effect>,
    /// The driver must end (a thread is gone).
    pub fatal: bool,
}

pub(super) struct Engine {
    store: Arc<Store>,
    refresh: Duration,
    lane: Lane<LoadId>,
    counter: u64,
    /// The time of the last step, to see the clock jump.
    last_seen: Option<Now>,
}

impl Engine {
    pub(super) fn new(store: Arc<Store>, refresh: Duration) -> Self {
        Engine {
            store,
            refresh,
            lane: Lane::new(),
            counter: 0,
            last_seen: None,
        }
    }

    /// The first step: nothing is loaded, the list is asked for at once.
    pub(super) fn start(&mut self, now: Now) -> Out {
        self.step(Input::Wake, now)
    }

    /// One input.
    pub(super) fn step(&mut self, input: Input, now: Now) -> Out {
        let mut out = Out::default();
        if self.store.take_reset() {
            // The state was thrown away: nothing is loaded, and what is out
            // describes a state that is gone.
            out.changed = true;
            self.lose(true);
        }
        out.changed |= self.check_jump(now);
        out.changed |= match input {
            Input::Loaded(id, reply) => self.loaded(id, reply, now),
            Input::Refresh => {
                self.lane.asap = true;
                false
            }
            Input::ThreadFailed => {
                out.fatal = true;
                false
            }
            Input::Tick | Input::Wake => false,
        };
        out.changed |= self.housekeeping(now, &mut out);
        // Said last, after every drop and start of this step, and before the
        // worker hands the load to the loader.
        self.store
            .trust(self.lane.current.map_or(0, LoadId::number));
        out
    }

    /// The wall clock moved further than the monotonic one: the machine slept
    /// or the clock was corrected forward.
    fn check_jump(&mut self, now: Now) -> bool {
        let Some(prev) = self.last_seen.replace(now) else {
            return false;
        };
        let wall = now.wall.saturating_sub(prev.wall);
        let mono = now.mono.saturating_sub(prev.mono);
        wall > mono.saturating_add(JUMP_GAP_MS) && self.lose(true)
    }

    /// What is due after every input: rows that are too old, the refresh or
    /// retry that fell due, and the load that may start.
    fn housekeeping(&mut self, now: Now, out: &mut Out) -> bool {
        let limit = millis(self.refresh).saturating_mul(2);
        let mut changed = false;
        if self.lane.aged(now.mono, limit) {
            changed |= self.lose(false);
        }
        self.lane.schedule(now.mono);
        changed | self.begin(now, out)
    }

    /// Start the load that is wanted, when none is out and the pace allows.
    fn begin(&mut self, now: Now, out: &mut Out) -> bool {
        if !self.lane.may_start(now.mono) {
            return false;
        }
        let Some(next) = self.counter.checked_add(1) else {
            // The counter is spent (never in practice): nothing new can be
            // applied, so the list keeps what it has.
            self.lane.want = false;
            return false;
        };
        self.counter = next;
        let id = LoadId(next);
        self.store.lock().feed.loading = true;
        self.lane.started(id, now.mono);
        out.effects.push(Effect::Load(id));
        true
    }

    /// The answer of load `id`. One of a load that was dropped is read for the
    /// slot it frees and nothing more: it describes the time before the loss.
    fn loaded(&mut self, id: LoadId, reply: Result<IndexRead, Error>, now: Now) -> bool {
        if self.lane.out != Some(id) {
            // Not the load this route awaits: it frees nothing, says nothing.
            return false;
        }
        self.lane.out = None;
        if self.lane.current != Some(id) {
            return std::mem::replace(&mut self.store.lock().feed.loading, false);
        }
        // Cleaning and bounding a long list takes time: done with no lock held.
        let ok = reply.is_ok();
        let index = match reply {
            Ok(read) => SessionIndex::from_read(read),
            Err(_) => SessionIndex::unreachable(),
        };
        let mut shared = self.store.lock();
        shared.index = index;
        shared.feed.loading = false;
        if ok {
            shared.feed.failures = 0;
            self.lane.succeeded(now.mono, self.refresh);
        } else {
            shared.feed.failures = shared.feed.failures.saturating_add(1);
            self.lane.failed(now.mono);
        }
        true
    }

    /// What was shown is not to be trusted any more: the rows go and a list
    /// that had them reads unknown. A list with no rows (unknown, or
    /// unreachable after a failed load) has nothing to take back and is left
    /// as it is; the schedule is reset either way.
    fn lose(&mut self, drop_call: bool) -> bool {
        let mut shared = self.store.lock();
        let shown = shared.index.has_rows();
        if shown {
            shared.index = SessionIndex::unknown();
        }
        drop(shared);
        self.lane.lost(drop_call);
        shown
    }
}

#[cfg(test)]
mod input_mapping {
    use super::{DriverInput, Input};

    /// A wrong mapping would compile and silently stop a thread panic from
    /// ending the driver, so the three are pinned.
    #[test]
    fn the_shared_thread_bodies_get_the_inputs_they_mean() {
        assert!(matches!(<Input as DriverInput>::tick(), Input::Tick));
        assert!(matches!(<Input as DriverInput>::wake(), Input::Wake));
        assert!(matches!(
            <Input as DriverInput>::thread_failed(),
            Input::ThreadFailed
        ));
    }
}
