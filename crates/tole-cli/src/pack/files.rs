//! The file operations of `tole pack apply`: reading the pack, creating a file
//! that does not exist yet. The user config is replaced by
//! [`crate::config::user_edit`].

use std::path::Path;

use anyhow::{anyhow, bail, Context};

use crate::config::user_edit::{plain, tmp_name, write_synced};
pub use crate::config::user_edit::{replace_config, Fill};

/// Reads a pack file: a regular file, not through a symlink, at most
/// [`super::schema::MAX_PACK_BYTES`], UTF-8.
pub fn read_pack(path: &Path) -> anyhow::Result<String> {
    match tole_core::delegation_report::read_plain_file(path, super::schema::MAX_PACK_BYTES) {
        Ok(Some(b)) => String::from_utf8(b).map_err(|_| anyhow!("{} is not UTF-8", path.display())),
        Ok(None) => bail!("no pack file {}", path.display()),
        Err(e) => bail!("the pack file {} is {e}", path.display()),
    }
}

/// The text of a file `apply` may have written (persona, skill): `None` when
/// absent, an error for a symlink, a FIFO or an oversized file.
pub fn read_text(path: &Path, cap: u64) -> anyhow::Result<Option<String>> {
    match tole_core::delegation_report::read_plain_file(path, cap) {
        Ok(b) => b
            .map(|b| String::from_utf8(b).map_err(|_| anyhow!("{} is not UTF-8", path.display())))
            .transpose(),
        Err(e) => bail!("{} is {e}", path.display()),
    }
}

/// Creates `path` with `text` only when nothing is there: the bytes are
/// written and synced to a temporary file, which is then linked to the final
/// name (atomic, and it fails when the name exists, symlinks included).
/// `Ok(false)` when the file already existed; nothing is ever overwritten.
pub fn create_new(path: &Path, text: &str) -> anyhow::Result<bool> {
    create_new_with(path, text, &plain)
}

/// [`create_new`] with its own writer. A failed write (disk full) is an error
/// that removes the partial file; only a name that exists means `Ok(false)`.
pub fn create_new_with(path: &Path, text: &str, fill: Fill) -> anyhow::Result<bool> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow!("no parent for {}", path.display()))?;
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let tmp = tmp_name(dir, path);
    write_synced(&tmp, text, Some(0o600), fill)
        .with_context(|| format!("writing {}", tmp.display()))?;
    let linked = std::fs::hard_link(&tmp, path);
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        // A file system without hard links: an exclusive create (mode 0600) instead.
        Err(_) => match write_synced(path, text, Some(0o600), fill) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(anyhow!("writing {}: {e}", path.display())),
        },
    }
}
