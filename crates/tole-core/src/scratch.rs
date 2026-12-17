//! The session scratch lifecycle (#1491): one sanctioned place where a
//! session's temporary artifacts live AND die, harness-managed on both ends.
//!
//! Root: `<tole data dir>/scratch/<session-id>/` (the `$CODECORA_HOME/tole/...`
//! convention, [`crate::paths`]). The directory is created best-effort when a
//! session starts and exported to `run_command` children as `TOLE_SCRATCH`
//! ([`SCRATCH_VAR`]), so an agent writes its throwaway scripts there instead of
//! `/tmp`.
//!
//! Cleanup is HARNESS-side, never an agent tool call:
//! - mission finalize ([`remove`]),
//! - `tole serve` stop ([`remove_registered`] — the dirs this process created),
//! - the orphan sweep ([`sweep`], run at mission/serve start): a scratch dir
//!   whose session file is gone, or that is older than [`ORPHAN_TTL`], is a
//!   crashed session's leftover and is reaped.
//!
//! Every step is best-effort: a failure logs to stderr and continues — janitor
//! work must never break the session it cleans up after.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// The environment variable carrying a session's scratch dir to its
/// `run_command` children (#1491).
pub const SCRATCH_VAR: &str = "TOLE_SCRATCH";

/// Under the tole data dir (`$CODECORA_HOME/tole/`).
const ROOT_NAME: &str = "scratch";

/// A scratch dir with no matching session file older than this is orphaned
/// debris of a crashed session and is reaped by [`sweep`]. Generous: a
/// resumable session may legitimately resume long after its last write.
pub const ORPHAN_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Scratch dirs this process registered (one per session it started), for
/// the serve-stop cleanup: a server must not reap a CLI mission's scratch
/// dir that merely shares the data dir.
static REGISTERED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

/// This process's own session (CLI faces build their registry before the
/// session id exists, so the fallback is consulted at execute time). Set
/// once per process by the mission host; a second, different id is refused
/// like [`crate::sandbox::command::set_sessions_dir`].
static PROCESS_SESSION: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn registered() -> &'static Mutex<HashSet<String>> {
    REGISTERED.get_or_init(|| Mutex::new(HashSet::new()))
}

fn process_session() -> &'static Mutex<Option<String>> {
    PROCESS_SESSION.get_or_init(|| Mutex::new(None))
}

/// A session id a scratch dir may be named after: the shape
/// `new_session_id` produces (alphanumerics plus `-`, `_`, `.`), never a
/// path. `None`: empty, or anything with a separator.
fn valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The scratch dir of `session_id`:
/// `<tole data dir>/scratch/<session-id>`. `None` when the data dir cannot
/// be resolved ([`crate::paths`]) or the id is not a session id.
pub fn scratch_dir(session_id: &str) -> Option<PathBuf> {
    if !valid_session_id(session_id) {
        return None;
    }
    crate::paths::tole_data_dir().map(|d| d.join(ROOT_NAME).join(session_id))
}

/// Create the session's scratch dir (best-effort). `Ok` carries the dir;
/// `None`: unresolvable, or the create failed (logged).
pub fn ensure(session_id: &str) -> Option<PathBuf> {
    let dir = scratch_dir(session_id)?;
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("tole: scratch dir {}: {e}", dir.display());
        return None;
    }
    Some(dir)
}

/// Mark a session's scratch dir as this process's responsibility (serve
/// stop removes exactly these). Registered sessions may repeat.
pub fn register(session_id: &str) {
    if scratch_dir(session_id).is_some() {
        registered()
            .lock()
            .expect("scratch register")
            .insert(session_id.to_owned());
    }
}

/// The process's own session (see [`PROCESS_SESSION`]): set it once at
/// session start, creating and registering the dir. The same id again is
/// fine; a different one is refused (one session per process).
pub fn set_process_session(session_id: &str) -> Option<PathBuf> {
    let mut slot = process_session().lock().expect("scratch session");
    if let Some(current) = slot.as_deref() {
        if current != session_id {
            eprintln!("tole: scratch: process session already {current}");
            return scratch_dir(current);
        }
        return ensure(session_id);
    }
    *slot = Some(session_id.to_owned());
    drop(slot);
    let dir = ensure(session_id);
    register(session_id);
    dir
}

/// Whether this process has a session (single-session faces consult the
/// process fallbacks for the scratch dir and the authored ledger).
pub fn process_session_set() -> bool {
    process_session().lock().expect("scratch session").is_some()
}

/// The scratch dir of the process's own session, when set ([`SCRATCH_VAR`]'s
/// value for `run_command` children of a face that never learned the id).
pub fn process_dir() -> Option<PathBuf> {
    let current = process_session().lock().expect("scratch session").clone();
    scratch_dir(&current?)
}

/// Delete a session's scratch dir (best-effort, logged on failure) and
/// forget it: the mission-finalize cleanup.
pub fn remove(session_id: &str) {
    if scratch_dir(session_id).is_none() {
        return;
    }
    registered()
        .lock()
        .expect("scratch register")
        .remove(session_id);
    {
        let mut slot = process_session().lock().expect("scratch session");
        if slot.as_deref() == Some(session_id) {
            *slot = None;
        }
    }
    match scratch_dir(session_id) {
        Some(dir) if dir.exists() => {
            if let Err(e) = std::fs::remove_dir_all(&dir) {
                eprintln!("tole: scratch cleanup {}: {e}", dir.display());
            }
        }
        _ => {}
    }
}

/// Delete every registered scratch dir ([`register`]) and forget them: the
/// `tole serve` stop cleanup. Returns how many dirs were removed.
pub fn remove_registered() -> usize {
    let ids: Vec<String> = registered()
        .lock()
        .expect("scratch register")
        .drain()
        .collect();
    let mut removed = 0;
    for id in ids {
        if let Some(dir) = scratch_dir(&id).filter(|d| d.exists()) {
            if std::fs::remove_dir_all(&dir).is_ok() {
                removed += 1;
            } else {
                eprintln!("tole: scratch cleanup {}: failed", dir.display());
            }
        }
    }
    removed
}

/// Reap orphaned scratch dirs: one whose session file is gone from
/// `sessions_dir` (`<id>.jsonl`), or whose last change is older than
/// [`ORPHAN_TTL`]. Run at mission/serve start; best-effort, logged.
pub fn sweep(sessions_dir: Option<&Path>, ttl: Duration) {
    let Some(root) = crate::paths::tole_data_dir().map(|d| d.join(ROOT_NAME)) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let id = entry.file_name().to_string_lossy().into_owned();
        if !valid_session_id(&id) {
            continue; // not ours to judge
        }
        let session_gone = sessions_dir.is_some_and(|d| !d.join(format!("{id}.jsonl")).exists());
        let expired = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age > ttl);
        if session_gone || expired {
            if let Err(e) = std::fs::remove_dir_all(entry.path()) {
                eprintln!("tole: scratch sweep {}: {e}", entry.path().display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_ids_are_validated() {
        assert!(valid_session_id("mission-173-a1b2"));
        assert!(!valid_session_id(""));
        assert!(!valid_session_id("../etc"));
        assert!(!valid_session_id("a/b"));
        assert!(!valid_session_id(".."));
        assert!(scratch_dir("a/b").is_none());
    }
}
