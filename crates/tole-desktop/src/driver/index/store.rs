//! The state shared between the worker and the UI's [`Handle`](super::Handle).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use tole_desktop_model::SessionIndex;

use super::view::IndexView;
pub use crate::driver::shared::handle::Feed;

/// The list and its feed change together under one lock.
#[derive(Debug, Default)]
pub(super) struct Shared {
    pub index: SessionIndex,
    pub feed: Feed,
}

/// Locked only for a bounded, I/O-free piece of work. A panic while it was held
/// may have left the state half changed, so the next lock throws it away: the
/// fresh state is unknown (no rows), the careful state, and the engine is told
/// to load again.
#[derive(Default)]
pub(super) struct Store {
    shared: Mutex<Shared>,
    reset: AtomicBool,
    /// The load the engine trusts now (its number), 0 for none. Written by the
    /// worker after every step; read by the loader between two pages, so a load
    /// the engine has dropped stops reading for an answer nobody will use.
    trusted: AtomicU64,
}

impl Store {
    pub(super) fn lock(&self) -> MutexGuard<'_, Shared> {
        match self.shared.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                *guard = Shared::default();
                self.shared.clear_poison();
                self.reset.store(true, Ordering::SeqCst);
                guard
            }
        }
    }

    /// Forget everything (the driver stopped, or died): unknown.
    pub(super) fn clear(&self) {
        *self.lock() = Shared::default();
    }

    pub(super) fn view(&self) -> IndexView {
        IndexView::of(&self.lock())
    }

    /// The worker says which load it trusts (0: none).
    pub(super) fn trust(&self, load: u64) {
        self.trusted.store(load, Ordering::SeqCst);
    }

    /// Whether load `load` is still the one the engine trusts.
    pub(super) fn trusts(&self, load: u64) -> bool {
        self.trusted.load(Ordering::SeqCst) == load
    }

    /// Whether the state was thrown away since the last call.
    pub(super) fn take_reset(&self) -> bool {
        // A lock finds a poisoned state and sets the flag: look first.
        drop(self.lock());
        self.reset.swap(false, Ordering::SeqCst)
    }
}
