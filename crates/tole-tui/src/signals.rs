//! SIGTERM and SIGHUP while the UI runs (#1544). Raw mode, the kitty keyboard
//! flags and bracketed paste outlive a process killed by the default action,
//! leaving the shell unusable. Here the first such signal only sets a flag
//! (signal-hook's safe `flag` API: no `unsafe` in this crate, AGENTS.md §6);
//! the event loop sees it at its next poll and ends with an error, which
//! settles the running turn (#1541) and lets the terminal guard restore the
//! terminal. A second signal while that runs takes the default action, so a
//! turn that does not wind down can still be killed.
//!
//! The loop may never get to look: on a terminal that hung up (its window
//! closed, the real SIGHUP) crossterm's reader keeps reading the dead tty and
//! never returns. A watcher thread therefore gives the loop [`GRACE`] after
//! the signal; if it has not begun to settle by then ([`settling`]), the
//! watcher restores what it can of the terminal and exits with the signal's
//! status (128 + its number), as the default action would have. A loop that
//! is settling is left alone: a running tool cannot be cancelled, and ending
//! the process under it would leave its child running unbounded and its
//! result unrecorded.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[cfg(unix)]
use signal_hook::{consts::signal, flag, low_level, SigId};

/// How long the loop has to begin winding down after a signal before the
/// watcher ends the process.
const GRACE: Duration = Duration::from_secs(2);

#[cfg(unix)]
const WATCHED: [i32; 2] = [signal::SIGTERM, signal::SIGHUP];

/// The loop has ended and settles its turn ([`settling`]).
static SETTLING: AtomicBool = AtomicBool::new(false);

/// The loop has ended, however it did, and winds down the running turn: the
/// watcher no longer ends the process.
pub(crate) fn settling() {
    SETTLING.store(true, Ordering::SeqCst);
}

/// Set while a signal takes its default action: outside the UI, and once one
/// has arrived. One flag for the process, because the actions that read it
/// stay registered for good (see `Drop`); a later UI run clears it again.
fn signalled() -> Arc<AtomicBool> {
    static FLAG: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    let flag = FLAG.get_or_init(|| {
        let flag = Arc::new(AtomicBool::new(true));
        // Before any action that sets the flag: signal-hook runs them in
        // order, and the first signal must still find it clear.
        #[cfg(unix)]
        for sig in WATCHED {
            let _ = flag::register_conditional_default(sig, Arc::clone(&flag));
        }
        flag
    });
    Arc::clone(flag)
}

/// The handlers for the UI's lifetime; dropping it removes them.
pub(crate) struct Signals {
    flag: Arc<AtomicBool>,
    /// The UI has ended: the watcher stops.
    done: Arc<AtomicBool>,
    watcher: Option<std::thread::JoinHandle<()>>,
    #[cfg(unix)]
    ids: Vec<SigId>,
}

impl Signals {
    /// Install the handlers (best effort: a signal that cannot be watched
    /// keeps its default action).
    pub(crate) fn install() -> Self {
        SETTLING.store(false, Ordering::SeqCst);
        let flag = signalled();
        let done = Arc::new(AtomicBool::new(false));
        let which = Arc::new(AtomicUsize::new(0));
        #[cfg(unix)]
        let ids = {
            let mut ids = Vec::new();
            for sig in WATCHED {
                ids.extend(flag::register_usize(sig, Arc::clone(&which), sig as usize).ok());
                ids.extend(flag::register(sig, Arc::clone(&flag)).ok());
            }
            ids
        };
        // Last: until here a signal still takes its default action.
        flag.store(false, Ordering::SeqCst);
        let watcher = {
            let (flag, done) = (Arc::clone(&flag), Arc::clone(&done));
            std::thread::Builder::new()
                .name("tole-tui-signals".into())
                .spawn(move || watch(&flag, &done, &which))
                .ok()
        };
        Self {
            flag,
            done,
            watcher,
            #[cfg(unix)]
            ids,
        }
    }

    /// A terminating signal has arrived.
    pub(crate) fn received(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

/// Wait for a signal; if the loop is not settling [`GRACE`] after it, restore
/// the terminal and exit.
fn watch(flag: &AtomicBool, done: &AtomicBool, which: &AtomicUsize) {
    let mut since: Option<Instant> = None;
    while !done.load(Ordering::SeqCst) {
        if flag.load(Ordering::SeqCst) && !SETTLING.load(Ordering::SeqCst) {
            let t = *since.get_or_insert_with(Instant::now);
            if t.elapsed() >= GRACE {
                crate::guard::restore_before_exit();
                if SETTLING.load(Ordering::SeqCst) {
                    continue; // The loop came back meanwhile.
                }
                let sig = which.load(Ordering::SeqCst) as i32;
                std::process::exit(128 + sig);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl Drop for Signals {
    /// The UI is gone: the signals take their default action again. Removing
    /// the handlers would not do that (signal-hook keeps its own handler
    /// installed, which would then swallow the signal), so the flag-setting
    /// actions go and the flag is set, which arms the default action.
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        if let Some(w) = self.watcher.take() {
            let _ = w.join();
        }
        // Before the setters go, so no signal finds the flag clear and unset.
        self.flag.store(true, Ordering::SeqCst);
        #[cfg(unix)]
        for id in self.ids.drain(..) {
            low_level::unregister(id);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// One SIGTERM sets the flag and does not end the process. (The only
    /// test that raises a signal: a second one would take the default
    /// action and end the test run.)
    #[test]
    fn a_sigterm_is_noticed_instead_of_killing_the_process() {
        // The UI ran before in this process: its end must not leave the
        // default action armed for this run.
        drop(Signals::install());
        let s = Signals::install();
        assert!(!s.received());
        low_level::raise(signal::SIGTERM).unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !s.received() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(s.received());
    }
}
