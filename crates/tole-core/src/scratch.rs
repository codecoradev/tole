//! Managed per-session scratch directory (#1491).
//!
//! RC-1 refuses a recursive `rm` rooted outside the workspace, so an agent
//! that stages a temp file in `/tmp` cannot clean it up (the exception for
//! self-authored files, `authored`, stops at the workspace too). The fix is a
//! lifecycle, not a relaxed guard: each session gets `<tole data dir>/scratch/
//! <session id>/` (outside every workspace), created lazily with mode 0700 and
//! handed to `run_command` children as `TOLE_SCRATCH`. The HARNESS removes it:
//! when the session's registry is dropped (mission end, `tole serve` session
//! close or stop, end of a run) and, for a crashed session, by an idle-age
//! sweep. No agent tool call deletes it.
//!
//! Every removal is confined to the scratch root: the root and the entry must
//! be real directories (a symlink is refused, never followed), the name must be
//! a session id (no separator, no `..`), and the canonical parent of the entry
//! must be the canonical root. `std::fs::remove_dir_all` does not follow
//! symlinks inside the tree.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// The variable a `run_command` child finds its scratch directory in.
pub const ENV_SCRATCH: &str = "TOLE_SCRATCH";
/// A scratch directory idle for longer than this belongs to a crashed session.
pub const ORPHAN_TTL: Duration = Duration::from_secs(7 * 24 * 3600);

/// `<tole data dir>/scratch`; `None` when the data dir cannot be resolved.
pub fn root() -> Option<PathBuf> {
    crate::paths::tole_data_dir().map(|d| d.join("scratch"))
}

/// A session id as the stores accept it: 1 to 64 of `[A-Za-z0-9_-]`.
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn bad(p: &Path, why: &str) -> io::Error {
    io::Error::other(format!("scratch: {} {why}", p.display()))
}

/// Create `p` (and, if `recursive`, its missing parents) private to the owner.
fn mkdir(p: &Path, recursive: bool) -> io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(recursive);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(p)
}

/// The metadata of `p` when it is a real directory (not a link, not a file).
fn real_dir(p: &Path) -> io::Result<std::fs::Metadata> {
    let m = std::fs::symlink_metadata(p)?;
    if m.is_dir() {
        Ok(m)
    } else {
        Err(bad(
            p,
            "is not a plain directory (a link or a file); refused",
        ))
    }
}

/// Create (if missing) and return `<root>/<id>`, private to the owner.
pub fn ensure_in(root: &Path, id: &str) -> io::Result<PathBuf> {
    if !valid_id(id) {
        return Err(bad(root, "refused a session id that is not a plain name"));
    }
    // The data dir may be a link the owner set up; only the two below are held to a real directory.
    if let Some(parent) = root.parent() {
        mkdir(parent, true)?;
    }
    let dir = root.join(id);
    for p in [root, dir.as_path()] {
        match mkdir(p, false) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => real_dir(p).map(drop)?,
        }
    }
    // Keep a live session's directory young for the orphan sweep.
    if let Ok(f) = std::fs::File::open(&dir) {
        let _ = f.set_modified(SystemTime::now());
    }
    dir.canonicalize()
}

/// Remove `<root>/<id>`. `Ok(false)`: nothing there. A link or file in its
/// place, or a root that is not a real directory, is refused, not followed.
pub fn remove_in(root: &Path, id: &str) -> io::Result<bool> {
    if !valid_id(id) {
        return Err(bad(root, "refused a session id that is not a plain name"));
    }
    match real_dir(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        r => r.map(drop)?,
    }
    let dir = root.join(id);
    match real_dir(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        r => r.map(drop)?,
    }
    let (canon, canon_root) = (dir.canonicalize()?, root.canonicalize()?);
    if canon.parent() != Some(canon_root.as_path()) || canon.file_name() != dir.file_name() {
        return Err(bad(&dir, "resolves outside the scratch root; refused"));
    }
    std::fs::remove_dir_all(&canon).map(|()| true)
}

/// Remove every session directory under `root` idle for longer than `ttl` at
/// `now`, except `keep`. Entries that are not a session-id-named real
/// directory (links, files, odd names) are left alone. Returns the number
/// removed.
pub fn sweep_in(root: &Path, ttl: Duration, now: SystemTime, keep: Option<&str>) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let mut n = 0;
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str().filter(|n| valid_id(n) && Some(*n) != keep) else {
            continue;
        };
        let idle = real_dir(&e.path())
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok());
        if idle.is_some_and(|d| d > ttl) && matches!(remove_in(root, name), Ok(true)) {
            n += 1;
        }
    }
    n
}

/// What a registry knows about the session it serves: its id (set by the turn
/// loop) and the scratch directories it made. Dropping it, which happens when
/// the session's registry goes, removes them.
#[derive(Debug, Default)]
pub struct SessionScope {
    id: Mutex<Option<String>>,
    made: Mutex<Vec<(PathBuf, String)>>,
    swept: AtomicBool,
    /// What the session created with the file tools (#1491, `authored`).
    ledger: crate::authored::Ledger,
    /// A scratch root other than the default; for tests.
    root: Option<PathBuf>,
}

impl SessionScope {
    /// A scope whose scratch root is `root` instead of the data dir's.
    pub fn with_root(root: PathBuf) -> Self {
        let mut s = Self::default();
        s.root = Some(root);
        s
    }

    pub(crate) fn ledger(&self) -> &crate::authored::Ledger {
        &self.ledger
    }

    /// The turn loop names the session being run.
    pub fn set_session(&self, id: &str) {
        *self.id.lock().unwrap_or_else(|e| e.into_inner()) = Some(id.to_owned());
    }

    /// This session's scratch directory, created on first use. `None` when
    /// the session is unknown or the directory cannot be made safely.
    pub fn scratch_dir(&self) -> Option<PathBuf> {
        let id = self.id.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        let root = self.root.clone().or_else(root)?;
        if !self.swept.swap(true, Ordering::SeqCst) {
            sweep_in(&root, ORPHAN_TTL, SystemTime::now(), Some(&id));
        }
        let dir = ensure_in(&root, &id).ok()?;
        let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
        if !made.iter().any(|(r, i)| *r == root && *i == id) {
            made.push((root, id));
        }
        Some(dir)
    }
}

impl Drop for SessionScope {
    fn drop(&mut self) {
        let made = self.made.get_mut().unwrap_or_else(|e| e.into_inner());
        for (root, id) in made.drain(..) {
            let _ = remove_in(&root, &id);
        }
    }
}
