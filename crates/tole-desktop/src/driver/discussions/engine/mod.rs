//! The decisions of the discussions driver, with no thread and no I/O.
//!
//! [`Engine::step`] takes one [`Input`] (an answer, a tick, an owner press) and
//! the two readings of time ([`Now`]), applies it to the model's view through
//! the adapter, and returns the [`Effect`]s the threads must carry out. The
//! rules:
//!
//! - **Three reads, three schedules.** The list, the helpers and the open
//!   discussion each have their own pace and backoff (`Lane`), so one that
//!   fails does not hold back the others; at most one call of each is out. The
//!   open discussion is read every 5 s while open, every 30 s once closed, and
//!   whenever the selection changes. There is no stream: the desktop polls.
//! - **Whether anything drives an open discussion** is only in its own read.
//!   The engine reads every open row (the list holds at most 200) one after the
//!   other (one a second, the pace of every route), a row without a reading
//!   first, and a new round a minute after the last began, or when it ended
//!   if that took longer: a round of N rows takes at least N seconds, so a
//!   reading is about a minute old for up to
//!   [`MAX_COUNTED_OPEN`](tole_desktop_model::discussions::MAX_COUNTED_OPEN)
//!   open rows and N seconds old past that, where the page gives no count. A
//!   row whose read failed, named another id or gave a state the page does
//!   not know is unread until the next round: the page then gives no count,
//!   and says so.
//! - **First load, refresh, pace, failure, age, sleep.** As the other drivers:
//!   one call of a route a second at most (a probe too, and one out at a time:
//!   a probe whose answer is no longer believed holds its slot until it comes), a failed call retried after 1 s
//!   doubling to 30 s for ever, rows older than twice the refresh (or that the
//!   machine slept through) kept in place but marked failed.
//! - **An action is one call, answered once.** Estimate, start, stop and resume
//!   run one at a time, each sent once whatever comes back. A start whose id (or,
//!   with none, whose request) is already queued or out is dropped, so one press
//!   cannot become two discussions.
//! - **An action racing a read.** After an answer to a start, stop or resume the
//!   list and the open discussion are due at once, and a read or probe that is
//!   out is no longer trusted: it may have read before the change.
//!
//! Deadlines are on the monotonic clock; the wall clock is read only to see
//! the jump.

mod acts;
mod reads;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use tole_client::{Discussion, DiscussionList, Error, Profiles};
use tole_desktop_model::discussions::{
    CallResult, DiscussionId, RawEstimate, RawStarted, StartRequest,
};

use super::store::Store;
use crate::driver::shared::lane::Lane;
use crate::driver::shared::thread::DriverInput;

/// The worker wakes at least this often.
pub(super) const TICK_EVERY: Duration = Duration::from_secs(1);
/// A wall clock that moves further than the monotonic one by more than this
/// between two steps was suspended or corrected: what was loaded is lost.
const JUMP_GAP_MS: u64 = 5_000;
/// What the page says when it takes rows back for being too old.
pub(super) const STALE: &str = "Not refreshed in time: this may be out of date";
/// Open rows are read again this often, for whether anything drives them.
pub(super) const REPROBE_EVERY: Duration = Duration::from_secs(60);
/// The open discussion is read this often while it is open.
const DETAIL_OPEN: Duration = Duration::from_secs(5);
/// ... and this often once it is closed.
const DETAIL_SHUT: Duration = Duration::from_secs(30);
/// Actions waiting for the actor. A press locks its own control, so a handful
/// at most are ever waiting; one more is answered as "no answer" at once.
const QUEUE_MAX: usize = 8;

pub(super) use crate::driver::shared::now::{millis, Now};

/// The identity of one call. They never repeat: after `u64::MAX` calls (never
/// reached in practice) none is given, nothing new starts and the page keeps
/// its last state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CallId(u64);

#[derive(Debug, Default)]
struct Calls(u64);

impl Calls {
    fn next(&mut self) -> Option<CallId> {
        self.0 = self.0.checked_add(1)?;
        Some(CallId(self.0))
    }
}

/// A read the reader thread makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReadJob {
    List,
    Profiles,
    /// The open discussion.
    Detail(DiscussionId),
    /// A discussion read for whether anything drives it.
    Probe(DiscussionId),
}

/// A call the owner's press makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Act {
    Estimate(StartRequest),
    Start(StartRequest),
    Stop(DiscussionId),
    Resume(DiscussionId),
}

/// What an action came to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Acted {
    Estimated(StartRequest, CallResult<RawEstimate>),
    Started(StartRequest, CallResult<RawStarted>),
    Stopped(DiscussionId, CallResult<()>),
    Resumed(DiscussionId, CallResult<()>),
}

/// What reaches the engine.
pub(super) enum Input {
    List(CallId, Result<DiscussionList, Error>),
    Profiles(CallId, Result<Profiles, Error>),
    Detail(CallId, DiscussionId, Result<Discussion, Error>),
    Probe(CallId, DiscussionId, Result<Discussion, Error>),
    Acted(CallId, Acted),
    /// The owner asked to load now.
    Refresh,
    /// Follow this discussion, or none.
    Select(Option<DiscussionId>),
    Do(Act),
    Tick,
    Wake,
    /// A driver thread died by a panic outside any call: the driver ends.
    ThreadFailed,
}

/// What a thread must do for the engine.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Effect {
    Read(CallId, ReadJob),
    Act(CallId, Act),
}

#[derive(Default)]
pub(super) struct Out {
    /// Something a view shows changed.
    pub changed: bool,
    pub effects: Vec<Effect>,
    /// The driver must end (a thread is gone).
    pub fatal: bool,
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

pub(super) struct Engine {
    store: Arc<Store>,
    calls: Calls,
    refresh: Duration,
    list: Lane<CallId>,
    profiles: Lane<CallId>,
    detail: Lane<CallId>,
    /// The discussion the detail lane follows.
    followed: Option<DiscussionId>,
    /// Open rows still to read for whether anything drives them.
    probes: VecDeque<DiscussionId>,
    /// The probe that is out: its call, the discussion, and whether its answer
    /// may still be believed (a stop or a resume answer, a lost clock, or a
    /// reset since it was sent says it may have read before the change).
    probe_out: Option<(CallId, DiscussionId, bool)>,
    /// Probes are paced like every route: not before this (monotonic).
    next_probe: u64,
    next_reprobe: Option<u64>,
    /// Actions waiting, oldest first, and the one that is out.
    queue: VecDeque<Act>,
    acting: Option<(CallId, Act)>,
    /// A round of probes is wanted (a list was just read).
    fill: bool,
    last_seen: Option<Now>,
}

impl Engine {
    pub(super) fn new(store: Arc<Store>, refresh: Duration) -> Self {
        let mut detail = Lane::new();
        detail.want = false;
        Engine {
            store,
            calls: Calls::default(),
            refresh,
            list: Lane::new(),
            profiles: Lane::new(),
            detail,
            followed: None,
            probes: VecDeque::new(),
            probe_out: None,
            next_probe: 0,
            next_reprobe: None,
            queue: VecDeque::new(),
            acting: None,
            fill: false,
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
            // describes a view that is gone.
            out.changed = true;
            self.followed = None;
            self.probes.clear();
            self.queue.clear();
            self.acting = None;
            self.lose_all(true);
        }
        out.changed |= self.check_jump(now);
        out.changed |= match input {
            Input::List(id, result) => self.list_loaded(id, result, now),
            Input::Profiles(id, result) => self.profiles_loaded(id, result, now),
            Input::Detail(id, did, result) => self.detail_loaded(id, &did, result, now),
            Input::Probe(id, did, result) => self.probe_loaded(id, &did, result),
            Input::Acted(id, acted) => self.acted(id, acted),
            Input::Refresh => {
                self.list.asap = true;
                self.profiles.asap = true;
                self.detail.asap = true;
                self.next_reprobe = Some(0);
                false
            }
            Input::Select(id) => self.select(id),
            Input::Do(act) => self.enqueue(act),
            Input::ThreadFailed => {
                out.fatal = true;
                false
            }
            Input::Tick | Input::Wake => false,
        };
        out.changed |= self.housekeeping(now, &mut out);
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
        wall > mono.saturating_add(JUMP_GAP_MS) && self.lose_all(true)
    }

    fn lose_all(&mut self, drop_call: bool) -> bool {
        let a = self.lose_list(drop_call);
        let b = self.lose_profiles(drop_call);
        let c = self.lose_detail(drop_call);
        self.probes.clear();
        if drop_call {
            self.distrust_probe();
        }
        self.next_reprobe = Some(0);
        a | b | c
    }

    /// What is due after every input: data that is too old, the refreshes and
    /// retries that fell due, and the calls that may start.
    fn housekeeping(&mut self, now: Now, out: &mut Out) -> bool {
        let limit = millis(self.refresh).saturating_mul(2);
        let mut changed = false;
        if self.list.aged(now.mono, limit) {
            changed |= self.lose_list(false);
        }
        if self
            .profiles
            .aged(now.mono, limit.max(millis(PROFILES_REFRESH) * 2))
        {
            changed |= self.lose_profiles(false);
        }
        if self
            .detail
            .aged(now.mono, millis(DETAIL_SHUT).saturating_mul(2))
        {
            changed |= self.lose_detail(false);
        }
        self.list.schedule(now.mono);
        self.profiles.schedule(now.mono);
        self.detail.schedule(now.mono);
        changed |= self.begin_list(now, out);
        changed |= self.begin_profiles(now, out);
        changed |= self.begin_detail(now, out);
        self.plan_probes(now);
        changed |= self.begin_probe(now, out);
        changed |= self.begin_act(out);
        changed
    }
}

/// Between two probes (they share the route of the open discussion's read).
pub(super) const PROBE_PACE: Duration = Duration::from_secs(1);

/// The helpers are read again this often (they change when the owner edits a
/// profile, rarely).
pub(super) const PROFILES_REFRESH: Duration = Duration::from_secs(120);
