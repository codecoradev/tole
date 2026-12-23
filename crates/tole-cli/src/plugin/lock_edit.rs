//! Changing a plugin lock: every load, change and save is made under one
//! exclusive lock (#1572), so two `tole` processes cannot write back what the
//! other just revoked. The lock is a sidecar of the USER lock
//! (`plugins.lock.lock`) also for a project lock: nothing is added to the
//! workspace.

use std::path::Path;

use tole_core::plugin_lock::{LockEntry, Lockfile};

use crate::config::user_edit::UserConfigLock;

/// Loads the lock at `path`, applies `change` and saves it. `change` failing
/// writes nothing.
pub fn edit(
    user: Option<&Path>,
    path: &Path,
    change: impl FnOnce(&mut Lockfile) -> Result<(), String>,
) -> Result<(), String> {
    let _held = user
        .map(UserConfigLock::acquire)
        .transpose()
        .map_err(|e| format!("{e:#}"))?;
    let mut lock = Lockfile::load(path)?;
    change(&mut lock)?;
    lock.save(path)
}

/// The entry of `name`, still exactly the one the owner was asked about.
pub fn reviewed<'a>(
    lock: &'a mut Lockfile,
    name: &str,
    seen: &LockEntry,
) -> Result<&'a mut LockEntry, String> {
    match lock.servers.get_mut(name) {
        Some(e) if e == seen => Ok(e),
        _ => {
            Err("the entry changed while it was being reviewed: nothing written, try again".into())
        }
    }
}
