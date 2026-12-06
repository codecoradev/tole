//! The harness of the end-to-end tests: a driver over a [`FakeApi`] and a
//! [`ManualClock`], and the waits that keep a test deterministic.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use tole_desktop_model::discussions::{DiscussionsCall, DiscussionsView, EstimateSlot, Problem};

use super::engine::TICK_EVERY;
use super::fixtures::{list_of, profiles_of, request, T0};
use super::{Busy, Config, DiscussionsDriver, Handle, DEFAULT_REFRESH, MAX_REFRESH};
use crate::driver::clock::ManualClock;
use crate::driver::fake::FakeApi;

pub(super) const PATIENCE: Duration = Duration::from_secs(10);

pub(super) struct Rig {
    pub clock: Arc<ManualClock>,
    pub driver: Option<DiscussionsDriver>,
    pub handle: Handle,
    changes: Arc<(Mutex<u64>, Condvar)>,
}

pub(super) fn config(seen: &Arc<(Mutex<u64>, Condvar)>) -> Config {
    let seen = Arc::clone(seen);
    Config {
        refresh: DEFAULT_REFRESH,
        on_change: Some(Arc::new(move || {
            *seen.0.lock().unwrap() += 1;
            seen.1.notify_all();
        })),
    }
}

impl Rig {
    pub(super) fn start(api: Arc<FakeApi>) -> Rig {
        let changes = Arc::new((Mutex::new(0u64), Condvar::new()));
        let cfg = config(&changes);
        Rig::start_with(api, cfg, changes)
    }

    pub(super) fn start_with(
        api: Arc<FakeApi>,
        cfg: Config,
        changes: Arc<(Mutex<u64>, Condvar)>,
    ) -> Rig {
        let clock = Arc::new(ManualClock::new(T0));
        let driver = DiscussionsDriver::start_with_ceiling(api, clock.clone(), cfg, MAX_REFRESH)
            .expect("start");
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
    pub(super) fn until(
        &self,
        why: &str,
        pred: impl Fn(&DiscussionsView) -> bool,
    ) -> DiscussionsView {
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

    /// Retry a command until the inbox has room for it.
    pub(super) fn send(&self, call: DiscussionsCall) {
        let end = Instant::now() + PATIENCE;
        while self.handle.call(call.clone()) == Err(Busy) {
            assert!(Instant::now() < end, "the inbox stays full");
            std::thread::yield_now();
        }
    }

    /// Returns once the worker has handled everything sent before this call:
    /// the inbox is in order, and following a discussion that is not there is a
    /// visible change.
    pub(super) fn worker_caught_up(&self) {
        let id = tole_desktop_model::discussions::DiscussionId::new("worker-mark").unwrap();
        self.send(DiscussionsCall::Select(Some(id.clone())));
        self.until("the worker caught up", |v| v.report.id == Some(id.clone()));
        self.send(DiscussionsCall::Select(None));
        self.until("the mark is gone", |v| v.report.id.is_none());
    }

    /// Returns once the worker has handled everything sent before this call
    /// and the actor has answered every call queued before it: a dry run that
    /// the fake refuses (nothing is scripted for it) is a visible change that
    /// comes last. Leaves one more dry run in the fake's record.
    pub(super) fn sync(&self, marker: &str) {
        let mut req = request(None);
        req.question = format!("sync {marker}");
        self.send(DiscussionsCall::Estimate(req.clone()));
        self.until("the worker and the actor caught up", |v| {
            v.estimate == EstimateSlot::Failed(req.clone(), Problem::NotReached)
        });
    }
}

/// A rig whose first reads are answered: the given rows and the helpers
/// `planner` and `skeptic`. Spare replies are left to the caller.
pub(super) fn known(rows: &[(&str, &str)]) -> (Arc<FakeApi>, Rig) {
    let api = FakeApi::new();
    api.reply_discussions(Ok(list_of(rows)));
    api.reply_profiles(Ok(profiles_of(&["planner", "skeptic"])));
    let rig = Rig::start(api.clone());
    rig.until("known", |v| {
        v.list.load == tole_desktop_model::Load::Ready
            && v.helpers.load == tole_desktop_model::Load::Ready
    });
    (api, rig)
}
