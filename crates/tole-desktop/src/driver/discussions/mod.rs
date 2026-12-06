//! The discussions driver: keeps the model's `DiscussionsView` (the Discussions
//! page and the report of one discussion, boards S15 and S14, #1036) true to a
//! serve, and carries the owner's calls.
//!
//! It connects the adapter's pure functions (`adapter::discussions`) to the
//! blocking client. It reads `GET /discussions` and `GET /profiles` when it
//! starts and on a slow timer ([`Config::refresh`], 15 s by default; the helpers
//! every two minutes) and whenever the owner asks ([`Handle::refresh`]); it reads
//! `GET /discussions/{id}` of the discussion the owner opened ([`Handle::select`])
//! every 5 s while it is open; and it makes the owner's four calls, each once
//! per press: the dry run `POST /discussions/estimate`, the start
//! `POST /discussions`, `POST /discussions/{id}/stop` and `.../resume`. The
//! rules are in `engine` (`Engine::step`), which has no thread and no I/O and is
//! what the tests drive.
//!
//! Not used: the event stream `GET /discussions/{id}/events`. The page polls the
//! discussion instead (one read in five seconds while it is open); a discussion
//! is minutes long, and polling needs no reconnect logic, no gap handling and
//! no second kind of thread.
//!
//! # Thread model
//!
//! Four threads, all started by [`DiscussionsDriver::start`], all stopped by
//! [`DiscussionsDriver::shutdown`]:
//!
//! | thread | does | blocks on |
//! |---|---|---|
//! | `worker` (1) | reads one bounded inbox, runs `Engine::step`, hands the effects to the I/O threads, tells the UI | the inbox |
//! | `reader` (1) | the reads, one at a time (list, helpers, the open discussion, the probes) | the call |
//! | `actor` (1) | the owner's calls, one at a time, each once | the call |
//! | `ticker` (1) | wakes the worker once a second | the clock |
//!
//! The actor is not the reader, so a read that hangs does not hold back a stop.
//! Only the worker changes the state, one input at a time, behind a mutex held
//! for the apply and nothing else (never across a call or a send); the UI's
//! callback runs after it is released. The inbox is bounded; an I/O thread
//! waits when it is full (an answer is never dropped), the ticker drops its
//! message, and the UI gets [`Busy`]. A call is bounded by the client (30 s per
//! read and per body).
//!
//! # Panics and stopping
//!
//! As the other drivers: a panic inside a call is that call's failure; a panic
//! anywhere else ends the driver and leaves the view not loaded
//! ([`Handle::is_running`] is false). `shutdown` raises one stop signal and
//! joins the threads for up to a timeout; a thread inside a call is reported as
//! detached and sends nothing the worker will read.
//!
//! # The one costly call
//!
//! A start spends the owner's budget and starts models. The model hands the
//! driver one `Start` per press, with the request's own id; the driver queues it
//! once (a second start with that id, queued or out, is dropped) and sends it
//! once, whatever comes back. An answer that never arrives is the page's to
//! word ("no answer"); asking again names the same id, and the serve's "that id
//! has a contract already" is read as the proof that the first try arrived.
//!
//! # Limits
//!
//! - A discussion started at the terminal shows up at the next refresh (15 s)
//!   or at once with [`Handle::refresh`].
//! - Whether anything drives an open discussion is only in its own read. The
//!   driver reads up to 12 open rows, one after the other, again every minute:
//!   with more open ones, or a failing read, the rail's count is "unknown", not
//!   a number.

mod engine;
mod store;
mod threads;
mod worker;

#[cfg(test)]
mod e2e_tests;
#[cfg(test)]
mod engine_acts_tests;
#[cfg(test)]
mod engine_detail_tests;
#[cfg(test)]
mod engine_tests;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod rig;

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Arc;
use std::time::Duration;

use tole_desktop_model::discussions::{DiscussionId, DiscussionsCall};

/// What the UI reads: the model's own plain-data view of the page.
pub use tole_desktop_model::discussions::DiscussionsView;

use self::engine::{Act, Engine, Input, TICK_EVERY};
use self::store::Store;
use self::threads::{actor, reader};
use self::worker::Worker;
use super::api::Api;
use super::clock::{Clock, Shutdown};
use super::runtime::{JoinReport, Threads};
use super::shared::handle::{self, clamp_refresh};
pub use super::shared::handle::{Busy, OnChange};
use super::shared::thread::{run_guarded, spawn_ticker, stop_threads, DROP_JOIN};

/// The refresh a driver makes when [`Config::refresh`] is left alone.
pub const DEFAULT_REFRESH: Duration = Duration::from_secs(15);
/// The shortest refresh a driver accepts (a shorter one is raised to this).
pub const MIN_REFRESH: Duration = Duration::from_secs(5);
/// The longest refresh a driver accepts (a longer one is lowered to this): the
/// age rule (rows older than twice the refresh are marked failed) would
/// otherwise mean nothing.
pub const MAX_REFRESH: Duration = Duration::from_secs(300);
/// The room in the worker's inbox.
const INBOX: usize = 64;
/// The room in front of the reader: four routes, one call each at most.
const READS: usize = 8;

pub struct Config {
    /// Read the list again this often after an answer (held between
    /// [`MIN_REFRESH`] and [`MAX_REFRESH`]).
    pub refresh: Duration,
    pub on_change: Option<OnChange>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            refresh: DEFAULT_REFRESH,
            on_change: None,
        }
    }
}

/// The UI's side of the driver: cheap to clone, usable from any thread.
#[derive(Clone)]
pub struct Handle {
    store: Arc<Store>,
    inbox: SyncSender<Input>,
    alive: Arc<AtomicBool>,
}

impl Handle {
    /// The page's data as of now: not loaded until the first answer comes.
    pub fn snapshot(&self) -> DiscussionsView {
        self.store.view()
    }

    /// Take one call of the page: read again now, follow a discussion, a dry
    /// run, a start, a stop or a resume. Each is at most one send. `Busy` when
    /// the inbox is full or the driver stopped: nothing was sent, press again.
    pub fn call(&self, call: DiscussionsCall) -> Result<(), Busy> {
        self.send(match call {
            DiscussionsCall::Refresh => Input::Refresh,
            DiscussionsCall::Select(id) => Input::Select(id),
            DiscussionsCall::Estimate(request) => Input::Do(Act::Estimate(request)),
            DiscussionsCall::Start(request) => Input::Do(Act::Start(request)),
            DiscussionsCall::Stop(id) => Input::Do(Act::Stop(id)),
            DiscussionsCall::Resume(id) => Input::Do(Act::Resume(id)),
        })
    }

    /// Read the list, the helpers and the open discussion again as soon as the
    /// pace allows (one call of a route a second at most).
    pub fn refresh(&self) -> Result<(), Busy> {
        self.call(DiscussionsCall::Refresh)
    }

    /// Follow `id` (read it now and while it is open), or none.
    pub fn select(&self, id: Option<DiscussionId>) -> Result<(), Busy> {
        self.call(DiscussionsCall::Select(id))
    }

    /// Whether the worker is running.
    pub fn is_running(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn send(&self, input: Input) -> Result<(), Busy> {
        handle::queue(&self.inbox, input)
    }
}

/// The running driver: owns its threads.
pub struct DiscussionsDriver {
    handle: Handle,
    stop: Shutdown,
    threads: Threads,
}

impl DiscussionsDriver {
    /// Start the threads. The first thing the worker does is ask for the list
    /// and the helpers; until they answer the view is not loaded. `Err` only
    /// when the system cannot start a thread (nothing is left running then).
    pub fn start(api: Arc<dyn Api>, clock: Arc<dyn Clock>, cfg: Config) -> io::Result<Self> {
        Self::start_with_ceiling(api, clock, cfg, MAX_REFRESH)
    }

    /// [`start`](Self::start) with another ceiling for the refresh: for a test
    /// whose clock is moved fast and must not reach the refresh by accident.
    pub(super) fn start_with_ceiling(
        api: Arc<dyn Api>,
        clock: Arc<dyn Clock>,
        cfg: Config,
        ceiling: Duration,
    ) -> io::Result<Self> {
        let store = Arc::new(Store::default());
        let stop = Shutdown::new();
        let alive = Arc::new(AtomicBool::new(true));
        let (inbox, inbox_rx) = sync_channel::<Input>(INBOX);
        let (reads_tx, reads_rx) = sync_channel(READS);
        let (acts_tx, acts_rx) = sync_channel(2);
        let handle = Handle {
            store: Arc::clone(&store),
            inbox: inbox.clone(),
            alive: Arc::clone(&alive),
        };
        let mut driver = DiscussionsDriver {
            handle,
            stop: stop.clone(),
            threads: Threads::new(),
        };
        let refresh = clamp_refresh(cfg.refresh, MIN_REFRESH, ceiling);
        let started = (|| {
            let t = &mut driver.threads;
            let worker = Worker {
                engine: Engine::new(Arc::clone(&store), refresh),
                inbox: inbox_rx,
                reads: reads_tx,
                acts: acts_tx,
                clock: Arc::clone(&clock),
                stop: stop.clone(),
                store: Arc::clone(&store),
                alive,
                on_change: cfg.on_change,
            };
            t.spawn("discussions-worker", move || worker.run())?;
            let (a, i, s) = (Arc::clone(&api), inbox.clone(), stop.clone());
            t.spawn("discussions-reader", move || {
                run_guarded(&i.clone(), || reader(a, reads_rx, i, s))
            })?;
            let (a, i, s) = (Arc::clone(&api), inbox.clone(), stop.clone());
            t.spawn("discussions-actor", move || {
                run_guarded(&i.clone(), || actor(a, acts_rx, i, s))
            })?;
            let (i, c, s) = (inbox.clone(), Arc::clone(&clock), stop.clone());
            spawn_ticker(t, "discussions-tick", i, c, s, TICK_EVERY)?;
            io::Result::Ok(())
        })();
        match started {
            Ok(()) => Ok(driver),
            Err(e) => {
                driver.stop(DROP_JOIN);
                Err(e)
            }
        }
    }

    /// The UI's side. Clones stay usable after the driver stops: they read a
    /// view that is not loaded and refuse commands.
    pub fn handle(&self) -> Handle {
        self.handle.clone()
    }

    /// Stop every thread and wait up to `timeout` for them.
    pub fn shutdown(mut self, timeout: Duration) -> JoinReport {
        self.stop(timeout)
    }

    fn stop(&mut self, timeout: Duration) -> JoinReport {
        stop_threads(&self.stop, &self.handle.inbox, &mut self.threads, timeout)
    }
}

impl Drop for DiscussionsDriver {
    fn drop(&mut self) {
        self.stop(DROP_JOIN);
    }
}
