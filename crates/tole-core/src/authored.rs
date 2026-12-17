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
//!
//! CONSUMER CONTRACT: the ledger's only destructive-tier consumer is the
//! #1491 rm exception in [`crate::subprocess::check_destructive_argv`],
//! which resolves targets exclusively through the harness-set
//! `$TOLE_SCRATCH/...` spelling. Entries recorded for files the session
//! merely EDITED (not created) therefore grant nothing outside the
//! session scratch dir. New ledger consumers must respect this scoping or
//! tighten `record`.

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
    /// foreign content stays refused). A target that does not exist is NOT
    /// covered — the literal argv spelling may be expanded by the shell
    /// into real foreign paths (tilde, variables, globs), while a ledger
    /// entry is always a real path the file tools actually wrote. Fail
    /// closed (cora review 2026-12-17: the previous missing-path shortcut
    /// let `rm -rf ~` through the nested-shell scan).
    pub fn covers(&self, target: &Path) -> bool {
        let Ok(meta) = std::fs::symlink_metadata(target) else {
            return false; // missing literal: fail closed
        };
        let canon = canon_lenient(target);
        if self.contains(&canon) {
            return true;
        }
        if meta.is_dir() {
            all_entries_authored(self, target)
        } else {
            false
        }
    }

    /// Resolve ONE `rm` target argv token into a concrete scratch path, for
    /// the RC-1 exception ([`crate::subprocess::check_destructive_argv`]).
    /// The only accepted spelling is the literal `$TOLE_SCRATCH/...` (or
    /// `${TOLE_SCRATCH}/...`) that the harness itself exports — bare
    /// `$TOLE_SCRATCH` is the scratch dir itself, `$TOLE_SCRATCH/*` its
    /// entries (judged by the directory sweep). Any other variable, glob,
    /// tilde or traversal spelling returns `None`: the shell could expand
    /// it into paths this static check cannot see, so it must stay
    /// refused. A missing literal is refused too — `rm -f` of it would be
    /// a no-op, and refusing costs nothing.
    pub fn expand_scratch_target(token: &str, scratch: &Path) -> Option<PathBuf> {
        let rest = token
            .strip_prefix("${TOLE_SCRATCH}")
            .or_else(|| token.strip_prefix("$TOLE_SCRATCH"))?;
        if rest.is_empty() {
            return Some(scratch.to_path_buf());
        }
        if rest == "/*" {
            // The entries of the scratch dir itself: `covers()` on the dir
            // runs the directory sweep (every entry must be authored).
            return Some(scratch.to_path_buf());
        }
        if rest.contains('$')
            || rest.contains('~')
            || rest.contains('*')
            || rest.contains('?')
            || rest.contains('[')
            || rest.contains("..")
        {
            return None;
        }
        // Extra leading slashes collapse mid-path in POSIX shells, so
        // `$TOLE_SCRATCH//x` is the same file as `$TOLE_SCRATCH/x`: trim
        // them instead of rejecting the normal spelling.
        let p = scratch.join(rest.trim_start_matches('/'));
        if p.symlink_metadata().is_err() {
            return None; // missing literal: fail closed
        }
        Some(p)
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
        // A missing literal is NOT covered: the shell may expand a
        // lookalike spelling into real foreign paths (cora review
        // 2026-12-17); fail closed.
        assert!(!ledger.covers(&dir.join("never-existed")));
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
