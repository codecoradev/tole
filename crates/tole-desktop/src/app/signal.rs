//! The wake-up between the backend's threads and the window's own thread.
//!
//! The backend calls `on_change` on its worker thread, with no lock held, and
//! the launch thread ends on a thread of its own. None of them may touch the
//! window or wait for it, so they do the one thing that cannot block: raise
//! this flag. The window's thread asks [`Signal::take`] (cheap, lock-free) on
//! its own timer and, when it says `true`, reads the view and repaints. A
//! hundred raises between two looks are one change, which is all the window
//! needs: it reads the whole view afresh.
//!
//! A window that sleeps until something wakes it (an event loop with no timer)
//! hands the signal one wake-up with [`Signal::set_wake`]: every raise then also
//! calls it, so the window looks at once instead of on a timer. The flag stays
//! the truth: the wake-up only says "look now", and a raise that came before the
//! wake-up was set is still there for the first look.

use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// What a window gives [`Signal::set_wake`]: cheap, never blocks, any thread.
type Wake = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Shared {
    flag: AtomicBool,
    wake: OnceLock<Wake>,
}

/// A shared "something changed" flag. Clones share the flag and the wake-up.
#[derive(Clone, Default)]
pub struct Signal(Arc<Shared>);

impl fmt::Debug for Signal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Signal")
            .field("raised", &self.0.flag.load(Ordering::SeqCst))
            .field("wake", &self.0.wake.get().is_some())
            .finish()
    }
}

impl Signal {
    pub fn new() -> Self {
        Signal::default()
    }

    /// Something changed. Never blocks (the wake-up, when there is one, must
    /// not either); safe from any thread. A wake-up that panics is let go: it
    /// must not end the backend's thread, and the flag is already set.
    pub fn raise(&self) {
        self.0.flag.store(true, Ordering::SeqCst);
        if let Some(wake) = self.0.wake.get() {
            let _ = catch_unwind(AssertUnwindSafe(|| wake()));
        }
    }

    /// Whether something changed since the last look; clears it.
    pub fn take(&self) -> bool {
        self.0.flag.swap(false, Ordering::SeqCst)
    }

    /// Call `wake` on every [`raise`](Self::raise) from now on, for a window
    /// that is asleep until something wakes it. One wake-up per signal: `false`
    /// (and `wake` dropped) when there is one already. It runs on the raising
    /// thread, so it must only ask the window to look, never touch it.
    pub fn set_wake(&self, wake: impl Fn() + Send + Sync + 'static) -> bool {
        self.0.wake.set(Box::new(wake)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn a_raise_is_seen_once_and_many_raises_are_one() {
        let signal = Signal::new();
        assert!(!signal.take(), "nothing raised yet");
        for _ in 0..100 {
            signal.raise();
        }
        assert!(signal.take());
        assert!(!signal.take(), "taken: clear until the next raise");
    }

    #[test]
    fn a_clone_on_another_thread_reaches_the_owner() {
        let signal = Signal::new();
        let there = signal.clone();
        std::thread::spawn(move || there.raise()).join().unwrap();
        assert!(signal.take());
    }

    #[test]
    fn a_wake_up_is_called_on_every_raise_of_any_clone_and_the_flag_stays_the_truth() {
        let signal = Signal::new();
        signal.raise(); // before the wake-up: still there for the first look
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        assert!(signal.set_wake(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "setting it raises nothing");
        assert!(signal.take(), "the early raise was kept");

        let there = signal.clone();
        std::thread::spawn(move || {
            there.raise();
            there.raise();
        })
        .join()
        .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(signal.take(), "two raises are one change");
        assert!(!signal.take());
    }

    #[test]
    fn there_is_one_wake_up_per_signal_and_the_first_stays() {
        let signal = Signal::new();
        let first = Arc::new(AtomicUsize::new(0));
        let second = Arc::new(AtomicUsize::new(0));
        let f = Arc::clone(&first);
        let s = Arc::clone(&second);
        assert!(signal.set_wake(move || {
            f.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(!signal.set_wake(move || {
            s.fetch_add(1, Ordering::SeqCst);
        }));
        signal.raise();
        assert_eq!(
            (first.load(Ordering::SeqCst), second.load(Ordering::SeqCst)),
            (1, 0)
        );
    }

    #[test]
    fn a_wake_up_that_panics_does_not_reach_the_raising_thread() {
        let signal = Signal::new();
        assert!(signal.set_wake(|| panic!("the window is gone")));
        signal.raise();
        assert!(signal.take(), "the flag is set before the wake-up runs");
        assert!(format!("{signal:?}").contains("wake: true"));
    }
}
