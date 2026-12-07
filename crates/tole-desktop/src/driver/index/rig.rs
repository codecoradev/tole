//! The harness of the end-to-end tests: a driver over a [`FakeApi`] and a
//! [`ManualClock`], and the waits that keep a test deterministic.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::engine::TICK_EVERY;
use super::fixtures::{page, T0};
use super::{Config, Handle, IndexDriver, IndexView, DEFAULT_REFRESH, MAX_REFRESH};
use crate::driver::clock::ManualClock;
use crate::driver::fake::FakeApi;

pub(super) const PATIENCE: Duration = Duration::from_secs(10);

pub(super) struct Rig {
    pub clock: Arc<ManualClock>,
    pub driver: Option<IndexDriver>,
    pub handle: Handle,
    changes: Arc<(Mutex<u64>, Condvar)>,
}

impl Rig {
    pub(super) fn start(api: Arc<FakeApi>) -> Rig {
        Rig::with_refresh(api, DEFAULT_REFRESH)
    }

    /// A rig whose driver is configured with `refresh` (the driver holds it
    /// between its own minimum and ceiling).
    pub(super) fn with_refresh(api: Arc<FakeApi>, refresh: Duration) -> Rig {
        let changes = Arc::new((Mutex::new(0u64), Condvar::new()));
        let seen = Arc::clone(&changes);
        let cfg = Config {
            refresh,
            on_change: Some(Arc::new(move || {
                *seen.0.lock().unwrap() += 1;
                seen.1.notify_all();
            })),
        };
        let clock = Arc::new(ManualClock::new(T0));
        let driver =
            IndexDriver::start_with_ceiling(api, clock.clone(), cfg, MAX_REFRESH).expect("start");
        // The ticker is asleep before the test moves the time.
        assert!(clock.wait_sleeps_begun(1, PATIENCE));
        Rig {
            clock,
            handle: driver.handle(),
            driver: Some(driver),
            changes,
        }
    }

    /// Wait until the view satisfies `pred`; returns it.
    pub(super) fn until(&self, why: &str, pred: impl Fn(&IndexView) -> bool) -> IndexView {
        let (count, wake) = &*self.changes;
        loop {
            let seen = *count.lock().unwrap();
            let v = self.handle.snapshot();
            if pred(&v) {
                return v;
            }
            let guard = count.lock().unwrap();
            let (_guard, out) = wake
                .wait_timeout_while(guard, PATIENCE, |c| *c == seen)
                .unwrap();
            assert!(
                !out.timed_out(),
                "timed out waiting for: {why}; view: {v:?}"
            );
        }
    }

    /// Move the monotonic clock by `d` once the ticker is asleep, and wait for
    /// it to sleep again. The wall clock stands still.
    pub(super) fn advance(&self, d: Duration) {
        let before = self.clock.sleeps_begun();
        self.clock.advance_monotonic(d);
        assert!(
            self.clock.wait_sleeps_begun(before + 1, PATIENCE),
            "the ticker sleeps again"
        );
    }

    pub(super) fn tick(&self) {
        self.advance(TICK_EVERY);
    }
}

/// A rig whose first load is answered with `n` sessions.
pub(super) fn known(n: usize) -> (Arc<FakeApi>, Rig) {
    let api = FakeApi::new();
    api.reply_index(Ok(page(n)));
    let rig = Rig::start(api.clone());
    rig.until("known", |v| v.index.rows().len() == n && v.index.has_rows());
    (api, rig)
}
