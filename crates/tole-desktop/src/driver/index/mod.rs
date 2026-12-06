//! The index driver: keeps the model's [`SessionIndex`] (the sidebar's list of
//! sessions, past and live) true to a serve, read-only.
//!
//! It connects the adapter's pure functions (`adapter::session_index`: the
//! pages of `GET /sessions/index` joined and mapped) to the blocking client. It
//! loads the list when it starts, again on a slow timer ([`Config::refresh`],
//! 30 s by default) and whenever asked ([`Handle::refresh`]), retries a failed
//! load with a backoff for ever, and hands the UI a plain-data [`IndexView`].
//! The rules are in `engine` (`Engine::step`), which has no thread and no I/O
//! and is what the tests drive; what a list is worth (unknown, ready, partial,
//! unreachable, and which rows are kept) is the model's
//! ([`SessionIndex::from_read`]).
//!
//! The serve has the one route: `GET /sessions/index?limit&cursor`, the
//! workspace's sessions newest first, metadata only (name, folder, last
//! activity, counts, live and busy). Nothing here invents a route or a row: no
//! preview, no waiting flag (the approvals queue and the open tasks say who
//! waits), no reply counter. A load reads at most five pages of 100; a longer
//! list is partial and says so.
//!
//! # Thread model
//!
//! Three threads, started by [`IndexDriver::start`], stopped by
//! [`IndexDriver::shutdown`]:
//!
//! | thread | does | blocks on |
//! |---|---|---|
//! | `worker` (1) | reads one bounded inbox, runs `Engine::step`, hands the load to the loader, tells the UI | the inbox |
//! | `loader` (1) | one load at a time: the pages of `GET /sessions/index` | the call |
//! | `ticker` (1) | wakes the worker once a second | the clock |
//!
//! Only the worker changes the state, one input at a time, behind a mutex that
//! is held for the apply and nothing else (never across a call or a send); the
//! UI's callback runs after it is released. The inbox is bounded: the loader
//! waits when it is full (an answer is never dropped), the ticker drops its
//! message, and the UI gets [`Busy`]. A call is bounded by the client (30 s per
//! read and per body, see [`ClientApi`](crate::driver::api::ClientApi)).
//!
//! # Panics and stopping
//!
//! As the skills driver: a panic inside a call is that call's failure; a panic
//! anywhere else ends the driver, which clears the state (the view reads
//! unknown) and makes [`Handle::is_running`] false. `shutdown` raises one stop
//! signal and joins the threads for up to a timeout; a loader inside a call is
//! reported as detached and sends nothing the worker will read.
//!
//! # When the list is known
//!
//! The list shows rows only after a load succeeded, and takes them back when
//! its next load fails (it reads unreachable), when the rows are older than
//! twice the refresh interval, or when the machine slept (both read unknown; a
//! list that has no rows, unreachable after a failed load, stays unreachable
//! until a load answers).
//! A session another face makes shows up at the next refresh (30 s, or at once
//! with [`Handle::refresh`]); there is no event for it.

mod engine;
mod store;
mod threads;
mod view;
mod worker;

#[cfg(test)]
mod e2e_tests;
#[cfg(test)]
mod engine_tests;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod rig;

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Arc;
use std::time::Duration;

use self::engine::{Engine, Input, TICK_EVERY};
use self::store::Store;
use self::threads::loader;
pub use self::view::IndexView;
use self::worker::Worker;
use super::api::Api;
use super::clock::{Clock, Shutdown};
use super::runtime::{JoinReport, Threads};
use super::shared::handle::{self, clamp_refresh};
pub use super::shared::handle::{Busy, Feed, OnChange};
use super::shared::thread::{run_guarded, spawn_ticker, stop_threads, DROP_JOIN};

/// The refresh a driver makes when [`Config::refresh`] is left alone.
pub const DEFAULT_REFRESH: Duration = Duration::from_secs(30);
/// The shortest refresh a driver accepts (a shorter one is raised to this).
pub const MIN_REFRESH: Duration = Duration::from_secs(5);
/// The longest refresh a driver accepts (a longer one is lowered to this): the
/// age rule (rows older than twice the refresh are not shown) would otherwise
/// mean nothing.
pub const MAX_REFRESH: Duration = Duration::from_secs(300);
/// The room in the worker's inbox.
const INBOX: usize = 64;

pub struct Config {
    /// Load the list again this often after an answer (held between
    /// [`MIN_REFRESH`] and [`MAX_REFRESH`]). Rows older than twice this are no
    /// longer shown.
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
    /// The list as of now: unknown until the first answer comes.
    pub fn snapshot(&self) -> IndexView {
        self.store.view()
    }

    /// Load the list again as soon as the pace allows (one load a second at
    /// most, any number of requests before it starts are one). A load that is
    /// already out does not satisfy it. The outcome shows in the view.
    pub fn refresh(&self) -> Result<(), Busy> {
        handle::queue(&self.inbox, Input::Refresh)
    }

    /// Whether the worker is running.
    pub fn is_running(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
}

/// The running driver: owns its threads.
pub struct IndexDriver {
    handle: Handle,
    stop: Shutdown,
    threads: Threads,
}

impl IndexDriver {
    /// Start the threads. The first thing the worker does is ask for the list;
    /// until it answers the view is unknown. `Err` only when the system cannot
    /// start a thread (nothing is left running then).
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
        let refresh = clamp_refresh(cfg.refresh, MIN_REFRESH, ceiling);
        let store = Arc::new(Store::default());
        let stop = Shutdown::new();
        let alive = Arc::new(AtomicBool::new(true));
        let (inbox, inbox_rx) = sync_channel::<Input>(INBOX);
        let (loads_tx, loads_rx) = sync_channel(1);
        let mut driver = IndexDriver {
            handle: Handle {
                store: Arc::clone(&store),
                inbox: inbox.clone(),
                alive: Arc::clone(&alive),
            },
            stop: stop.clone(),
            threads: Threads::new(),
        };
        let started = (|| {
            let t = &mut driver.threads;
            let worker = Worker {
                engine: Engine::new(Arc::clone(&store), refresh),
                inbox: inbox_rx,
                loads: loads_tx,
                clock: Arc::clone(&clock),
                stop: stop.clone(),
                store: Arc::clone(&store),
                alive,
                on_change: cfg.on_change,
            };
            t.spawn("index-worker", move || worker.run())?;
            let (a, i, s) = (Arc::clone(&api), inbox.clone(), stop.clone());
            let st = Arc::clone(&store);
            t.spawn("index-load", move || {
                run_guarded(&i.clone(), || loader(a, loads_rx, i, s, st))
            })?;
            let (i, c, s) = (inbox.clone(), Arc::clone(&clock), stop.clone());
            spawn_ticker(t, "index-tick", i, c, s, TICK_EVERY)?;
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
    /// list that is unknown and refuse commands.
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

impl Drop for IndexDriver {
    fn drop(&mut self) {
        self.stop(DROP_JOIN);
    }
}
