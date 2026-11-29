//! Read-only checks of `tole sessions archive` (#1020) that are not about one move.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// The archive directory must not be open to group or others: a copy keeps the
/// mode of its source, so a 0755 directory would show session content.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let m = fs::metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mode = m.permissions().mode();
        if mode & 0o077 != 0 {
            return Err(format!(
                "the destination {0} is open to group or others (mode {1:o}); archived files keep \
                 their own mode, so close it first: chmod 700 '{0}'",
                dir.display(),
                mode & 0o777
            ));
        }
    }
    let _ = dir;
    Ok(())
}

/// More than one name for the file: tole never makes one, and a hard-linked
/// backup could be open by a writer through its own lock sidecar.
pub fn multi_linked(m: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::MetadataExt::nlink(m) > 1
    }
    #[cfg(not(unix))]
    {
        let _ = m;
        false
    }
}

/// (device, inode, length): what "the same file" means for the copy. The mtime is
/// left out on purpose: network file systems round it, and the bytes are compared.
pub fn ident(m: &fs::Metadata) -> (u64, u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino(), m.len())
    }
    #[cfg(not(unix))]
    {
        (0, 0, m.len())
    }
}

/// Two names of one regular file (a leftover temp name that is a hard link of the
/// published file).
pub fn same_inode(a: &Path, b: &Path) -> bool {
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(x), Ok(y)) => x.is_file() && y.is_file() && ident(&x) == ident(&y),
        _ => false,
    }
}

/// The directory to create must not sit in a parent that group or others can
/// write without the sticky bit: they could rename our 0700 directory away and
/// put theirs in its place (a sticky parent such as /tmp is fine).
pub fn safe_parent(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    if let Some(p) = dir.parent() {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(p)
            .map_err(|e| format!("{}: {e}", p.display()))?
            .permissions()
            .mode();
        if mode & 0o022 != 0 && mode & 0o1000 == 0 {
            return Err(format!(
                "the parent {0} can be written by group or others without the sticky bit, so \
                 another user could replace the archive directory; use a private parent or \
                 chmod go-w '{0}'",
                p.display()
            ));
        }
    }
    let _ = dir;
    Ok(())
}

/// `a` and `b` are regular files with the same length and the same bytes.
pub fn same_file(a: &Path, b: &Path) -> io::Result<bool> {
    let (ma, mb) = (fs::symlink_metadata(a)?, fs::symlink_metadata(b)?);
    if !ma.is_file() || !mb.is_file() || ma.len() != mb.len() {
        return Ok(false);
    }
    same_handles(&mut File::open(a)?, &mut File::open(b)?, ma.len())
}

/// The first `len` bytes of two open files are the same (by handle: the file
/// compared is the file that is then synced and checked, not a name).
pub fn same_handles(a: &mut File, b: &mut File, len: u64) -> io::Result<bool> {
    a.seek(SeekFrom::Start(0))?;
    b.seek(SeekFrom::Start(0))?;
    let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    let mut left = len;
    while left > 0 {
        let n = left.min(x.len() as u64) as usize;
        a.read_exact(&mut x[..n])?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(true)
}
