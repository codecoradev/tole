//! The file half of moving a session file out of the store (#1020, `tole sessions
//! archive`): the writer lock, where an archive may be, and the copy, verify and
//! publish steps. The host decides what may move; no byte of a file is changed here.
//! Unstable and for the CLI host only: hidden from the docs, not a supported API.
#![doc(hidden)]

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{lock_writer, StorageError, WriterLock};
use crate::safe_dir::SafeDir;

/// The exclusive writer lock of one session file, held while this lives.
pub struct SessionLock {
    _lock: WriterLock,
}

/// Takes the writer lock of `path` without waiting, the one a writer holds
/// (`StorageError::Locked` when one does). It does not read, replay or repair
/// the file, so the bytes of a session to be moved stay as they are.
pub fn try_lock_session(path: &Path) -> Result<SessionLock, StorageError> {
    let (dir, name) = SafeDir::for_file(path)?;
    let _lock = lock_writer(&dir, &name)?;
    Ok(SessionLock { _lock })
}

/// What the writer lock let us see of a file: any later difference means
/// something wrote it although it was locked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub len: u64,
    pub mtime: SystemTime,
    #[cfg(unix)]
    ident: (u64, u64),
}

impl Snapshot {
    pub fn of(m: &fs::Metadata) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            len: m.len(),
            mtime: m.modified()?,
            #[cfg(unix)]
            ident: (m.dev(), m.ino()),
        })
    }
}

/// The archive directory after the checks.
#[derive(Debug)]
pub struct Dest {
    /// Canonical (or, when it does not exist, the canonical parent plus the name).
    pub dir: PathBuf,
    pub exists: bool,
}

/// `dir` is `sessions` or lies below it (by name, or by file identity, which
/// also catches a bind mount of the sessions directory).
fn inside(dir: &Path, sessions: &Path) -> bool {
    dir.ancestors()
        .any(|a| a == sessions || same_dir(a, sessions))
}

#[cfg(unix)]
fn same_dir(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((fs::metadata(a), fs::metadata(b)), (Ok(x), Ok(y)) if (x.dev(), x.ino()) == (y.dev(), y.ino()))
}

#[cfg(not(unix))]
fn same_dir(_: &Path, _: &Path) -> bool {
    false
}

/// Check `to` against the sessions directory: it must be a real directory (or a
/// name whose parent is one), not a symbolic link, and not inside `sessions`.
pub fn resolve_dest(to: &Path, sessions: &Path) -> Result<Dest, String> {
    let sessions = match sessions.canonicalize() {
        Ok(s) => Some(s),
        // A store that does not exist has nothing the destination could be inside of.
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => {
            return Err(format!(
                "cannot read the sessions directory {}: {e}",
                sessions.display()
            ))
        }
    };
    let (dir, exists) = match fs::symlink_metadata(to) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err(format!(
                "{} is a symbolic link: give the real directory (a link could lead into the sessions directory)",
                to.display()
            ))
        }
        Ok(m) if !m.is_dir() => return Err(format!("{} is not a directory", to.display())),
        Ok(_) => (to.canonicalize().map_err(|e| format!("{}: {e}", to.display()))?, true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let name = to
                .file_name()
                .ok_or_else(|| format!("--to {} does not name a directory", to.display()))?;
            let parent = match to.parent() {
                Some(p) if !p.as_os_str().is_empty() => p,
                _ => Path::new("."),
            };
            let parent = parent.canonicalize().map_err(|e| {
                format!("the parent of {} must exist: {e}", to.display())
            })?;
            (parent.join(name), false)
        }
        Err(e) => return Err(format!("{}: {e}", to.display())),
    };
    if let Some(s) = sessions.as_deref().filter(|s| inside(&dir, s)) {
        return Err(format!(
            "the destination {} is the sessions directory or inside it; choose a directory outside {}",
            dir.display(),
            s.display()
        ));
    }
    Ok(Dest { dir, exists })
}

/// Make the data and the directory entries of `dir` durable (unix only: other
/// platforms have no directory fsync and the call succeeds without one).
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

/// A `DirBuilder` that creates directories owner-only on unix (`0700`);
/// default semantics elsewhere (a Windows directory ACL is per-parent, there
/// is no mode argument).
fn dir_builder_owner_only() -> fs::DirBuilder {
    #[cfg(unix)]
    {
        let mut b = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b
    }
    #[cfg(not(unix))]
    {
        fs::DirBuilder::new()
    }
}

/// Create the archive directory, owner-only on unix, one level (its parent
/// exists), and make its entry durable.
pub fn create_dest(dir: &Path) -> io::Result<()> {
    let b = dir_builder_owner_only();
    b.create(dir)?;
    if fs::symlink_metadata(dir)?.file_type().is_symlink() {
        return Err(io::Error::other("the new directory is a symbolic link"));
    }
    dir.parent().map_or(Ok(()), sync_dir)
}

/// The archive directory exists, created owner-only on first use.
pub fn ensure_dest(dir: &Path) -> io::Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => Err(io::Error::other("not a directory")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => create_dest(dir),
        Err(e) => Err(e),
    }
}

/// Create `tmp` (never an existing file) and copy the first `snap.len` bytes of
/// `src` into it, with the source's permissions and modification time, then
/// fsync it. `Err` of kind `AlreadyExists` means `tmp` was not ours to write.
pub fn copy_to_temp(
    src: &mut File,
    meta: &fs::Metadata,
    snap: &Snapshot,
    tmp: &Path,
) -> io::Result<()> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut out = o.open(tmp)?;
    src.seek(SeekFrom::Start(0))?;
    let n = io::copy(&mut (&*src).take(snap.len), &mut out)?;
    if n != snap.len {
        return Err(io::Error::other("the source is shorter than it was"));
    }
    out.set_permissions(meta.permissions())?;
    out.set_modified(snap.mtime)?;
    out.sync_all()
}

/// Every byte of `a` and `b` is the same and both are `len` long.
fn same_bytes(a: &mut File, b: &mut File, len: u64) -> io::Result<bool> {
    const CHUNK: usize = 64 * 1024;
    a.seek(SeekFrom::Start(0))?;
    b.seek(SeekFrom::Start(0))?;
    let (mut x, mut y) = (vec![0u8; CHUNK], vec![0u8; CHUNK]);
    let mut left = len;
    while left > 0 {
        let n = left.min(CHUNK as u64) as usize;
        let read = a
            .read_exact(&mut x[..n])
            .and_then(|()| b.read_exact(&mut y[..n]));
        match read {
            Ok(()) if x[..n] == y[..n] => left -= n as u64,
            Ok(()) => return Ok(false),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    Ok(a.read(&mut x[..1])? == 0 && b.read(&mut y[..1])? == 0)
}

/// The copy at `tmp`, read back from the file system, equals the source byte
/// for byte, and the source is still what the lock let us see. (A read after
/// an fsync is served by the page cache: this proves the bytes written, not the
/// medium.)
pub fn verify(src: &mut File, snap: &Snapshot, tmp: &Path) -> Result<(), String> {
    let unchanged = |src: &File| {
        let now = src
            .metadata()
            .and_then(|m| Snapshot::of(&m))
            .map_err(|e| e.to_string())?;
        match &now == snap {
            true => Ok(()),
            false => Err(
                "the source changed while it was copied (a writer ignored the lock)".to_string(),
            ),
        }
    };
    unchanged(src)?;
    let mut copy = File::open(tmp).map_err(|e| format!("cannot read the copy back: {e}"))?;
    let len = copy.metadata().map_err(|e| e.to_string())?.len();
    if len != snap.len {
        return Err(format!("the copy is {len} bytes, the source {}", snap.len));
    }
    if !same_bytes(src, &mut copy, snap.len).map_err(|e| format!("verifying: {e}"))? {
        return Err("the copy differs from the source".into());
    }
    unchanged(src)
}

/// Give `tmp` its final name without ever replacing a file (see [`link_with`]).
/// `Ok(true)` when the temp name could not be removed.
pub fn publish(tmp: &Path, dest: &Path) -> Result<bool, String> {
    publish_with(&|a, b| fs::hard_link(a, b), tmp, dest)
}

/// [`publish`] with the link call given, so a test can force the fallback.
pub fn publish_with(
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
    tmp: &Path,
    dest: &Path,
) -> Result<bool, String> {
    Ok(link_with(link, tmp, dest)? && fs::remove_file(tmp).is_err())
}

/// A hard link fails when the name is taken. Only "no hard links here" (EPERM,
/// ENOTSUP, ENOSYS, EXDEV) falls back to an absent check and a rename; any other
/// error (ENOSPC, EIO, EMLINK, ...) fails. `Ok(true)`: linked, `tmp` still exists.
pub fn link_with(
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
    tmp: &Path,
    dest: &Path,
) -> Result<bool, String> {
    use io::ErrorKind::{AlreadyExists, CrossesDevices, PermissionDenied, Unsupported};
    let taken = || format!("{} already exists; it is not overwritten", dest.display());
    match link(tmp, dest) {
        Ok(()) => return Ok(true),
        Err(e) if e.kind() == AlreadyExists => return Err(taken()),
        Err(e) if !matches!(e.kind(), PermissionDenied | Unsupported | CrossesDevices) => {
            return Err(format!("cannot link the copy into place: {e}"))
        }
        Err(_) => {}
    }
    if fs::symlink_metadata(dest).is_ok() {
        return Err(taken());
    }
    fs::rename(tmp, dest).map_err(|e| format!("cannot give the copy its name: {e}"))?;
    Ok(false)
}
