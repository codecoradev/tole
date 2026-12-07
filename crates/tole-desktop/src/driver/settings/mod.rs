//! The settings driver: reads what the Settings pages show from a serve,
//! read-only and only when asked.
//!
//! It calls `GET /info`, `GET /models` and `GET /profiles` (one after the
//! other, each bounded by the client) when the owner opens the pages or presses
//! "Read again" ([`Handle::refresh`]), maps each answer through the adapter
//! (`adapter::settings`) and hands the UI a plain-data
//! [`SettingsFeed`](tole_desktop_model::settings::SettingsFeed). There is no
//! timer and no stream: a setting does not change under the owner's hands, so
//! a page that is not open costs nothing, and one read per press or opening is
//! one read.
//!
//! Nothing here writes. The serve has no route that changes its configuration
//! (config and profiles are owner-only files), so this driver has no command
//! beyond "read".
//!
//! # Thread model
//!
//! One thread, `settings-read`, takes requests from a bounded inbox and makes
//! the calls itself (it owns no lock while it does): the UI's [`Handle`] never
//! blocks. Requests made while a request waits are one request
//! ([`Handle::refresh`] sets a flag first); a request made while a read is out
//! waits for it and then makes one more, because the read that is out may have
//! started before the owner changed the file. A panic inside a call is that
//! route's failure; a panic anywhere else ends the driver and leaves the feed
//! unread ([`Handle::is_running`] is then false).
//!
//! # When a read is known
//!
//! A route's answer replaces the one before it whole, a failure included: the
//! pages never keep a value a later read could not confirm. Until the first
//! answer the feed is `Unread`, which the model draws as "not read yet", never
//! as an empty list or a zero.

use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tole_desktop_model::settings::SettingsFeed;

use super::api::Api;
use super::clock::Shutdown;
use super::guard::{guarded, panicked};
use super::runtime::{JoinReport, Threads};
use super::shared::handle;
pub use super::shared::handle::{Busy, OnChange};
use crate::adapter::settings::{helpers_read, models_read, serve_read};

#[cfg(test)]
mod tests;

/// How long dropping the driver waits for its thread.
const DROP_JOIN: Duration = Duration::from_millis(500);

pub struct Config {
    pub on_change: Option<OnChange>,
}

enum Input {
    /// Read the routes.
    Read,
    /// Look at the stop signal.
    Wake,
}

type Feed = Mutex<SettingsFeed>;

fn lock(feed: &Feed) -> MutexGuard<'_, SettingsFeed> {
    // The feed is replaced whole; a panic cannot leave it half written.
    feed.lock().unwrap_or_else(|p| p.into_inner())
}

/// The UI's side of the driver: cheap to clone, usable from any thread.
#[derive(Clone)]
pub struct Handle {
    feed: Arc<Feed>,
    inbox: SyncSender<Input>,
    wanted: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
}

impl Handle {
    /// What was read, as of now: `Unread` until the first answers come.
    pub fn snapshot(&self) -> SettingsFeed {
        lock(&self.feed).clone()
    }

    /// Read the three routes again. Any number of requests before the read
    /// starts are one; a request while a read is out makes one more read after
    /// it. The outcome shows in the feed. [`Busy`] when the driver stopped.
    pub fn refresh(&self) -> Result<(), Busy> {
        if !self.alive.load(Ordering::SeqCst) {
            return Err(Busy);
        }
        if self.wanted.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        handle::queue(&self.inbox, Input::Read).inspect_err(|_| {
            self.wanted.store(false, Ordering::SeqCst);
        })
    }

    /// Whether the thread is running.
    pub fn is_running(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
}

/// The running driver: owns its thread.
pub struct SettingsDriver {
    handle: Handle,
    stop: Shutdown,
    threads: Threads,
}

struct Worker {
    api: Arc<dyn Api>,
    inbox: Receiver<Input>,
    feed: Arc<Feed>,
    wanted: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    stop: Shutdown,
    on_change: Option<OnChange>,
}

impl SettingsDriver {
    /// Start the thread. Nothing is read until [`Handle::refresh`]. `Err` only
    /// when the system cannot start a thread.
    pub fn start(api: Arc<dyn Api>, cfg: Config) -> io::Result<Self> {
        let (inbox, rx) = sync_channel::<Input>(1);
        let feed = Arc::new(Feed::default());
        let wanted = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let stop = Shutdown::new();
        let worker = Worker {
            api,
            inbox: rx,
            feed: Arc::clone(&feed),
            wanted: Arc::clone(&wanted),
            alive: Arc::clone(&alive),
            stop: stop.clone(),
            on_change: cfg.on_change,
        };
        let mut threads = Threads::new();
        threads.spawn("settings-read", move || worker.run())?;
        Ok(SettingsDriver {
            handle: Handle {
                feed,
                inbox,
                wanted,
                alive,
            },
            stop,
            threads,
        })
    }

    /// The UI's side. Clones stay usable after the driver stops: they read an
    /// unread feed and refuse requests.
    pub fn handle(&self) -> Handle {
        self.handle.clone()
    }

    /// Stop the thread and wait up to `timeout` for it. A thread inside a call
    /// is not waited for (the client has no cancel): it is reported as
    /// detached and sends nothing the UI reads.
    pub fn shutdown(mut self, timeout: Duration) -> JoinReport {
        self.stop(timeout)
    }

    fn stop(&mut self, timeout: Duration) -> JoinReport {
        self.stop.trigger();
        self.handle.alive.store(false, Ordering::SeqCst);
        let _ = self.handle.inbox.try_send(Input::Wake);
        self.threads.join(timeout)
    }
}

impl Drop for SettingsDriver {
    fn drop(&mut self) {
        self.stop(DROP_JOIN);
    }
}

impl Worker {
    fn run(self) {
        // Whatever ends the loop, the feed is cleared after it: a page never
        // claims a read that no driver stands behind.
        let _ = catch_unwind(AssertUnwindSafe(|| self.work()));
        self.stop.trigger();
        *lock(&self.feed) = SettingsFeed::default();
        self.alive.store(false, Ordering::SeqCst);
        handle::notify(&self.on_change);
    }

    fn work(&self) {
        while let Ok(input) = self.inbox.recv() {
            if self.stop.is_set() {
                return;
            }
            if let Input::Read = input {
                // A request made from now on is a new one: this read may have
                // started before what the owner changed.
                self.wanted.store(false, Ordering::SeqCst);
                self.read();
            }
        }
    }

    fn read(&self) {
        lock(&self.feed).reading = true;
        handle::notify(&self.on_change);
        let api = &self.api;
        let serve = serve_read(guarded(|| api.info()).unwrap_or_else(|| Err(panicked())));
        let models = models_read(guarded(|| api.models()).unwrap_or_else(|| Err(panicked())));
        let helpers = helpers_read(guarded(|| api.profiles()).unwrap_or_else(|| Err(panicked())));
        if self.stop.is_set() {
            return;
        }
        *lock(&self.feed) = SettingsFeed {
            serve,
            models,
            helpers: helpers.read,
            helpers_left_out: helpers.left_out,
            reading: false,
        };
        handle::notify(&self.on_change);
    }
}
