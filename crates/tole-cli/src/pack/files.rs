//! The file operations of `tole pack apply`: reading the pack, creating a file
//! that does not exist yet, and replacing the user config atomically.

use std::io::Write;
use std::path::Path;

use anyhow::{anyhow, bail, Context};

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

/// How the bytes get into the file (a seam so a failing write can be tested).
pub type Fill<'a> = &'a dyn Fn(&mut std::fs::File, &str) -> std::io::Result<()>;

fn plain(f: &mut std::fs::File, text: &str) -> std::io::Result<()> {
    f.write_all(text.as_bytes())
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

/// Replaces the user config with `text`: a uniquely named temporary file in the
/// same directory (mode 0600, or the old file's mode), synced, then renamed
/// over it, then the directory is synced. The caller has read the old file
/// without following a symlink.
pub fn replace_config(path: &Path, text: &str) -> anyhow::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow!("no parent for {}", path.display()))?;
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        std::fs::symlink_metadata(path)
            .map(|m| m.permissions().mode() & 0o777)
            .ok()
    };
    #[cfg(not(unix))]
    let mode = None;
    let tmp = tmp_name(dir, path);
    let done = write_synced(&tmp, text, mode.or(Some(0o600)), &plain)
        .with_context(|| format!("writing {}", tmp.display()))
        .and_then(|()| {
            std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
        });
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done?;
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

fn tmp_name(dir: &Path, path: &Path) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    dir.join(format!(".{name}.pack-{}-{nanos:x}", std::process::id()))
}

/// Exclusive create of `path` (mode `mode`), then `fill` and a sync. When the
/// write or the sync fails, the file this call created is removed.
#[cfg_attr(not(unix), allow(unused_variables))]
fn write_synced(path: &Path, text: &str, mode: Option<u32>, fill: Fill) -> std::io::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(m);
    }
    let mut f = opts.open(path)?;
    let done = fill(&mut f, text).and_then(|()| f.sync_all());
    if done.is_err() {
        drop(f);
        let _ = std::fs::remove_file(path);
    }
    done
}
