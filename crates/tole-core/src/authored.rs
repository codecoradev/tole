//! The per-session authored-path ledger (#1491): the harness's memory of
//! what THIS session's file tools created, consulted by RC-1
//! ([`crate::subprocess::check_destructive_argv`]) to reclassify a recursive
//! `rm` whose every target the session itself authored to the Write tier
//! instead of a refusal.
//!
//! The ledger is in-memory for the session's lifetime: NOT persisted, and
//! NOT writable through any agent tool — only `write_file` / `edit_file`
//! record into it, at the point their result is produced. That is what
//! makes the exception unspoofable: a session can only ever widen it with
//! paths its own file tools successfully wrote.
//!
//! A ledger is shared by the tools of one session (the roster hands the
//! same handle to `write_file`, `edit_file`, `run_command` and
//! `job_start`). A process that runs one session (CLI mission) may instead
//! use the process fallback set by [`crate::scratch::set_process_session`].

use crate::paths::canon_lenient;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, Default)]
pub struct AuthoredLedger {
    inner: Arc<Mutex<HashSet<PathBuf>>>,
}

/// The process-fallback ledger (single-session processes; see the module
/// text). Set by [`crate::scratch::set_process_session`].
static PROCESS_LEDGER: OnceLock<AuthoredLedger> = OnceLock::new();

impl AuthoredLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a path this session's file tools successfully wrote. The
    /// path is stored canonicalized, so an `rm` argv spelling of the same
    /// file resolves to the same entry.
    pub fn record(&self, path: &Path) {
        self.inner
            .lock()
            .expect("authored ledger")
            .insert(canon_lenient(path));
    }

    /// Whether the ledger knows `path` directly.
    pub fn contains(&self, path: &Path) -> bool {
        self.inner
            .lock()
            .expect("authored ledger")
            .contains(&canon_lenient(path))
    }

    /// Whether a recursive deletion of `target` would touch ONLY authored
    /// content. True when the target itself is authored; for a directory,
    /// every file under it must be authored (a directory sweep containing
    /// foreign content stays refused). A target that does not exist is
    /// trivially covered: `rm -f` of a missing path deletes nothing.
    pub fn covers(&self, target: &Path) -> bool {
        if target.symlink_metadata().is_err() {
            return true; // nothing exists to protect
        }
        let canon = canon_lenient(target);
        if self.contains(&canon) {
            return true;
        }
        let Ok(meta) = std::fs::symlink_metadata(target) else {
            return false;
        };
        if meta.is_dir() {
            all_entries_authored(self, target)
        } else {
            false
        }
    }
}

fn all_entries_authored(ledger: &AuthoredLedger, dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false; // unreadable: fail closed
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if !all_entries_authored(ledger, &path) {
                return false;
            }
        } else if !ledger.contains(&path) {
            return false;
        }
    }
    true
}

/// The ledger of the process's own session, when one was set.
pub fn process_ledger() -> Option<&'static AuthoredLedger> {
    // Also set when the scratch dir could not be created: the ledger must
    // not silently span sessions, so the flag is the process session's.
    crate::scratch::process_session_set().then(|| PROCESS_LEDGER.get_or_init(AuthoredLedger::new))
}

/// Effective ledger for a tool: its own handle, else the process fallback.
pub fn effective(own: &Option<AuthoredLedger>) -> Option<&AuthoredLedger> {
    own.as_ref().or_else(|| process_ledger())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_files_dirs_and_missing() {
        let dir = std::env::temp_dir().join(format!("tole-authored-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let own = dir.join("own.txt");
        std::fs::write(&own, "x").unwrap();
        let foreign = sub.join("foreign.txt");
        std::fs::write(&foreign, "x").unwrap();

        let ledger = AuthoredLedger::new();
        ledger.record(&own);
        assert!(ledger.covers(&own));
        assert!(ledger.covers(&dir.join("never-existed")));
        // Directory sweep containing foreign content: refused.
        assert!(!ledger.covers(&dir));
        assert!(!ledger.covers(&foreign));
        // Everything under a directory authored: covered.
        std::fs::remove_file(&foreign).unwrap();
        let second = sub.join("second.txt");
        std::fs::write(&second, "x").unwrap();
        ledger.record(&second);
        assert!(ledger.covers(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
