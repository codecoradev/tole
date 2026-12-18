//! Host wiring for sibling change notices (#380).
//!
//! A child agent (spawned by `agent_start`) finds its identity and the
//! shared touch log in its environment. When present, its file tools are
//! wrapped so every successful access is recorded, and a watcher thread
//! folds the shared log and queues a notice into the run's soft-interrupt
//! queue when a sibling changes a file this child read or wrote. Outside a
//! child (no env) everything here is a no-op.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tole_core::cancel::CancelToken;
use tole_core::sibling_watch::{SiblingWatcher, TouchRecorder, Tracked};
use tole_core::tool::Tool;

/// How often the watcher folds the shared log. Notices are only ever
/// delivered at the turn loop's next safe point, so this bounds latency,
/// not correctness.
pub const POLL_INTERVAL: Duration = Duration::from_millis(300);

/// A child's identity and the shared log it reports to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracking {
    pub agent: String,
    pub log: PathBuf,
}

/// Read the child identity from the environment. `None` when this is not
/// a tracked child, or when the id is not a well-formed agent id (never
/// trusted blindly: it ends up in the shared log).
pub fn tracking_from_env(env: &dyn Fn(&str) -> Option<String>) -> Option<Tracking> {
    tole_core::child_env::sibling(env).map(|(agent, log)| Tracking { agent, log })
}

/// Wrap a file tool so its successful accesses are recorded (child agents) and
/// its creations are kept in the authored-file ledger.
pub fn track(tool: Box<dyn Tool>, tracking: Option<&Tracking>, root: &Path) -> Box<dyn Tool> {
    let tool: Box<dyn Tool> = match tracking {
        Some(t) => Box::new(Tracked::new(
            tool,
            TouchRecorder::new(t.agent.clone(), t.log.clone(), root),
        )),
        None => tool,
    };
    Box::new(tole_core::authored::Authored::new(tool, root.to_path_buf()))
}

/// Background watcher; stops when dropped.
pub struct Watcher {
    stop: Arc<AtomicBool>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Start folding the shared log, queueing a notice into `cancel`'s
/// soft-interrupt queue for every sibling change. A full queue drops the
/// notice (it is informational); a read error is reported once.
pub fn start_watcher(tracking: &Tracking, cancel: &CancelToken, every: Duration) -> Watcher {
    let stop = Arc::new(AtomicBool::new(false));
    let (flag, token) = (Arc::clone(&stop), cancel.clone());
    // Start at the end of the shared log: its history predates this child.
    let (mut watcher, mut reported) =
        match SiblingWatcher::from_end(tracking.agent.clone(), tracking.log.clone()) {
            Ok(w) => (w, false),
            Err(e) => {
                eprintln!("tole: sibling tracking: cannot read the touch log: {e}");
                (
                    SiblingWatcher::new(tracking.agent.clone(), tracking.log.clone()),
                    true,
                )
            }
        };
    std::thread::spawn(move || {
        while !flag.load(Ordering::SeqCst) {
            match watcher.poll() {
                Ok(notices) => {
                    for n in notices {
                        let _ = token.interrupts().push_notice(&n.text());
                    }
                }
                Err(e) if !reported => {
                    reported = true;
                    eprintln!("tole: sibling tracking: cannot read the touch log: {e}");
                }
                Err(_) => {}
            }
            std::thread::sleep(every);
        }
    });
    Watcher { stop }
}
