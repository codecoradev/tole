//! Read-only checks of `tole sessions archive` (#1020) that are not about one move.

use std::fs::{self, File};
use std::io::{self, Read};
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

/// `a` and `b` are regular files with the same length and the same bytes.
pub fn same_file(a: &Path, b: &Path) -> io::Result<bool> {
    let (ma, mb) = (fs::symlink_metadata(a)?, fs::symlink_metadata(b)?);
    if !ma.is_file() || !mb.is_file() || ma.len() != mb.len() {
        return Ok(false);
    }
    let (mut fa, mut fb) = (File::open(a)?, File::open(b)?);
    let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    let mut left = ma.len();
    while left > 0 {
        let n = left.min(x.len() as u64) as usize;
        fa.read_exact(&mut x[..n])?;
        fb.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(true)
}
