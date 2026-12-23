//! SIGTERM and SIGHUP while the UI runs (#1544). Raw mode, the kitty keyboard
//! flags and bracketed paste outlive a process killed by the default action,
//! leaving the shell unusable. Here the first such signal only sets a flag
//! (signal-hook's safe `flag` API: no `unsafe` in this crate, AGENTS.md §6);
//! the event loop sees it at its next poll and ends with an error, which
//! settles the running turn (#1541) and lets the terminal guard restore the
//! terminal. A second signal while that runs takes the default action, so a
//! turn that does not wind down can still be killed.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[cfg(unix)]
use signal_hook::{consts::signal, flag, low_level, SigId};

/// The handlers for the UI's lifetime; dropping it removes them.
pub(crate) struct Signals {
    flag: Arc<AtomicBool>,
    #[cfg(unix)]
    ids: Vec<SigId>,
}

impl Signals {
    /// Install the handlers (best effort: a signal that cannot be watched
    /// keeps its default action).
    pub(crate) fn install() -> Self {
        let flag = Arc::new(AtomicBool::new(false));
        #[cfg(unix)]
        {
            let mut ids = Vec::new();
            for sig in [signal::SIGTERM, signal::SIGHUP] {
                // The default action must be registered first: it looks at
                // the flag before this signal sets it. It stays registered
                // for good (see `Drop`).
                let _ = flag::register_conditional_default(sig, Arc::clone(&flag));
                ids.extend(flag::register(sig, Arc::clone(&flag)).ok());
            }
            Self { flag, ids }
        }
        #[cfg(not(unix))]
        Self { flag }
    }

    /// A terminating signal has arrived.
    pub(crate) fn received(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

impl Drop for Signals {
    /// The UI is gone: the signals take their default action again. Removing
    /// the handlers would not do that (signal-hook keeps its own handler
    /// installed, which would then swallow the signal), so the flag-setting
    /// actions go and the flag is set, which arms the default action.
    fn drop(&mut self) {
        #[cfg(unix)]
        for id in self.ids.drain(..) {
            low_level::unregister(id);
        }
        self.flag.store(true, Ordering::SeqCst);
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
