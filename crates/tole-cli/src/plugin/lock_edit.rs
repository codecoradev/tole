//! Changing a plugin lock: every load, change and save is made under one
//! exclusive lock (#1572), so two `tole` processes cannot write back what the
//! other just revoked. The lock is a sidecar of the USER lock
//! (`plugins.lock.lock`) also for a project lock: nothing is added to the
//! workspace.

use std::path::Path;

use tole_core::plugin_lock::{LockEntry, Lockfile};

use crate::config::user_edit::UserConfigLock;

/// Loads the lock at `path`, applies `change` and saves it. `change` failing
/// writes nothing. Returns the held lock: `approve` keeps it until its ledger
/// lines are written, so a revoke cannot land between the two.
///
/// A project lock only narrows what the user lock allows, so it is changed
/// without the lock, with a warning, when the user's data directory cannot be
/// written. A lock another process holds is always an error.
pub fn edit(
    user: Option<&Path>,
    path: &Path,
    change: impl FnOnce(&mut Lockfile) -> Result<(), String>,
) -> Result<Option<UserConfigLock>, String> {
    let held = match user.map(UserConfigLock::acquire) {
        None => None,
        Some(Ok(l)) => Some(l),
        Some(Err(e)) if user != Some(path) && not_writable(&e) => {
            eprintln!("tole: changing the project lock without the plugin lock: {e:#}");
            None
        }
        Some(Err(e)) => return Err(format!("{e:#}")),
    };
    let mut lock = Lockfile::load(path)?;
    change(&mut lock)?;
    lock.save(path)?;
    Ok(held)
}

/// The sidecar cannot be created because of where it is, not because it is held.
pub fn not_writable(e: &anyhow::Error) -> bool {
    use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
    e.chain()
        .filter_map(|c| c.downcast_ref::<std::io::Error>())
        .any(|e| matches!(e.kind(), PermissionDenied | ReadOnlyFilesystem))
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
