//! Rewriting the user config: the one read, edit and rename every `tole`
//! command goes through (`a` at a prompt, `tole hook`, `tole sandbox set`,
//! `tole pack apply`; `tole config onboard` creates it under the same lock).
//!
//! Two `tole` processes cannot lose each other's edit: [`edit`] holds an
//! exclusive advisory lock from the read to the rename. The lock is on a
//! sidecar, `config.toml.lock`, because the rename replaces the config's inode;
//! the sidecar stays empty and is never deleted (removing a lock file others
//! may have open is a race). When something else deletes it, a waiting process
//! locks the file now at that path, not the one that is gone (Unix; the holder
//! at the time of the deletion cannot be protected).
//!
//! What the lock does not cover: a program that does not take it, such as a
//! text editor. The file is read again right before the rename and the edit is
//! given up when it changed; a save that lands between that check and the
//! rename (microseconds) is still lost.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};

use super::MAX_CONFIG_BYTES;

/// Largest user config an edit reads (`tole hook remove` may shrink a file
/// that is over the size `tole` loads).
const MAX_CONFIG: u64 = 1024 * 1024;

/// How long an edit waits for another `tole`: an edit takes milliseconds, and
/// a human may be waiting at a prompt.
const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_STEP: Duration = Duration::from_millis(10);

/// The exclusive lock on the user config at a path, released on drop. The
/// trust store (`config::project_trust`) takes the same kind on its own path.
#[derive(Debug)]
pub struct UserConfigLock(File);

impl UserConfigLock {
    /// The sidecar that is locked: the config's name plus `.lock`.
    pub fn path_for(config: &Path) -> PathBuf {
        let mut name = config.file_name().unwrap_or_default().to_os_string();
        name.push(".lock");
        config.with_file_name(name)
    }

    /// Takes the lock, creating the directory and the sidecar (mode 0600) when
    /// they are missing. An error, never a hang, when it stays taken.
    pub fn acquire(config: &Path) -> anyhow::Result<Self> {
        Self::acquire_within(config, LOCK_WAIT)
    }

    pub fn acquire_within(config: &Path, wait: Duration) -> anyhow::Result<Self> {
        let dir = config
            .parent()
            .ok_or_else(|| anyhow!("no parent for {}", config.display()))?;
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let lock = Self::path_for(config);
        let mut opts = OpenOptions::new();
        // Append: the sidecar's content is never read or changed.
        opts.read(true).append(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // A planted link is not followed, a planted FIFO does not block.
            opts.mode(0o600)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_FLAG_OPEN_REPARSE_POINT: open a link itself, not its target
            // (then refused as not a regular file).
            opts.custom_flags(0x0020_0000);
        }
        let open = || {
            let file = opts
                .open(&lock)
                .with_context(|| format!("opening the lock file {}", lock.display()))?;
            if !file.metadata()?.is_file() {
                bail!("the lock file {} is not a regular file", lock.display());
            }
            Ok(file)
        };
        let mut file = open()?;
        let until = Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) if still_at(&file, &lock) => return Ok(Self(file)),
                Ok(()) if Instant::now() < until => {
                    std::thread::sleep(LOCK_STEP);
                    file = open()?;
                }
                Ok(()) => bail!("the lock file {} keeps being replaced", lock.display()),
                Err(TryLockError::WouldBlock) if Instant::now() < until => {
                    std::thread::sleep(LOCK_STEP);
                }
                Err(TryLockError::WouldBlock) => bail!(
                    "another tole process is editing {} (it still holds {} after {wait:?}); \
                     nothing was written, try again",
                    config.display(),
                    lock.display()
                ),
                Err(TryLockError::Error(e)) => {
                    return Err(anyhow!(e).context(format!("locking {}", lock.display())))
                }
            }
        }
    }
}

/// Whether `path` still names the open `file`. Its lock means nothing to a
/// process that opens the path after the file was deleted (#1599).
#[cfg(unix)]
fn still_at(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |m: std::fs::Metadata| (m.dev(), m.ino());
    match (file.metadata(), std::fs::symlink_metadata(path)) {
        (Ok(held), Ok(named)) => id(held) == id(named),
        _ => false,
    }
}

/// std has no stable file identity here.
#[cfg(not(unix))]
fn still_at(_: &File, _: &Path) -> bool {
    true
}

impl Drop for UserConfigLock {
    fn drop(&mut self) {
        // Explicit: a child forked by another thread holds a copy of the
        // descriptor until it execs, and closing ours would not release it.
        let _ = self.0.unlock();
    }
}

/// One edit of the user config at `path`. `plan` gets the current text and
/// returns the new one (`None`: nothing to write) and a result.
///
/// It runs twice: without the lock, so a refusal or a no-op creates nothing and
/// works in a directory that cannot be written, and again on the text read
/// under the lock, which is the plan that is written.
pub fn edit<T>(
    path: &Path,
    plan: impl Fn(&str) -> anyhow::Result<(Option<String>, T)>,
) -> anyhow::Result<T> {
    if let (None, out) = plan(&read_config(path)?)? {
        return Ok(out);
    }
    let _lock = UserConfigLock::acquire(path)?;
    let old = read_config(path)?;
    let (new, out) = plan(&old)?;
    let Some(new) = new else {
        return Ok(out);
    };
    // For writers that take no lock (a text editor): see the module docs.
    if read_config(path)? != old {
        bail!(
            "{} changed while it was being edited; nothing was written, try again",
            path.display()
        );
    }
    replace_config(path, &new)?;
    Ok(out)
}

/// The user config text (empty when absent), read without following a symlink.
pub fn read_config(path: &Path) -> anyhow::Result<String> {
    match tole_core::delegation_report::read_plain_file(path, MAX_CONFIG) {
        Ok(Some(b)) => String::from_utf8(b).map_err(|_| anyhow!("{} is not UTF-8", path.display())),
        Ok(None) => Ok(String::new()),
        Err(e) => bail!("the user config {} is {e}", path.display()),
    }
}

/// The user config text, read without following a symlink. A file over the
/// size `tole` itself loads (64 KiB) is refused: editing it would not help.
pub fn read_user_config(path: &Path) -> anyhow::Result<String> {
    let text = read_config(path)?;
    check_size(path, &text)?;
    Ok(text)
}

/// Refuses a config text over the size `tole` loads.
pub fn check_size(path: &Path, text: &str) -> anyhow::Result<()> {
    if text.len() as u64 > MAX_CONFIG_BYTES {
        bail!(
            "the user config {} is already over the {} KiB limit tole loads",
            path.display(),
            MAX_CONFIG_BYTES / 1024
        );
    }
    Ok(())
}

/// How the bytes get into the file (a seam so a failing write can be tested).
pub type Fill<'a> = &'a dyn Fn(&mut std::fs::File, &str) -> std::io::Result<()>;

pub(crate) fn plain(f: &mut std::fs::File, text: &str) -> std::io::Result<()> {
    f.write_all(text.as_bytes())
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
    let old = std::fs::symlink_metadata(path).ok();
    let fill = |f: &mut File, text: &str| {
        old.iter().for_each(|old| keep_access(f, old));
        plain(f, text)
    };
    let tmp = tmp_name(dir, path);
    let done = write_synced(&tmp, text, Some(0o600), &fill)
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

/// Gives the new file the group and the mode of the `old` one, whatever the
/// umask. Without its group the group bits go too: they would let another group
/// in. What the file system refuses leaves the file private (0600), which is no
/// reason to lose the edit.
#[cfg(unix)]
fn keep_access(f: &File, old: &std::fs::Metadata) {
    use std::os::unix::fs::{fchown, MetadataExt, PermissionsExt};
    let same = f.metadata().is_ok_and(|m| m.gid() == old.gid())
        || fchown(f, None, Some(old.gid())).is_ok();
    let mode = old.mode() & if same { 0o777 } else { 0o707 };
    let _ = f.set_permissions(std::fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn keep_access(_: &File, _: &std::fs::Metadata) {}

pub(crate) fn tmp_name(dir: &Path, path: &Path) -> std::path::PathBuf {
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
pub(crate) fn write_synced(
    path: &Path,
    text: &str,
    mode: Option<u32>,
    fill: Fill,
) -> std::io::Result<()> {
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
