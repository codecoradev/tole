//! Lines of the plugin ledger, appended next to the user lock.

use std::path::Path;

use tole_core::ledger::LedgerStore as _;
use tole_core::plugin_lock;

pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Appends one ledger line next to the user lock `user` (names and
/// hashes only).
pub fn record_event(user: &Path, event: &str, server: &str, hash: &str) {
    append(user, plugin_lock::ledger_line(event, server, hash, now()));
}

/// Appends the grant or revoke of one secret (its NAME) of `server`.
pub fn record_secret(user: &Path, event: &str, server: &str, secret: &str) {
    append(
        user,
        plugin_lock::secret_ledger_line(event, server, secret, now()),
    );
}

/// Puts the default flip's fallback in the ledger next to the user config
/// (#748): `consumer` (`verify` or `turnend`) is `optional` only by default
/// and ran without a sandbox because the host has none. The sink the `tole`
/// binary registers with `tole_core::sandbox::command::set_fallback_sink`.
pub fn record_consumer_fallback(consumer: &str, reason: &str) {
    if let Some(user) = crate::config::user_config_path() {
        append(
            &user,
            plugin_lock::consumer_fallback_ledger_line(consumer, reason, now()),
        );
    }
}

pub(super) fn append(user: &Path, line: String) {
    let Some(dir) = user.parent() else {
        return;
    };
    let mut store = crate::ledger_file::FileStore::new(dir.join(plugin_lock::LEDGER_FILE));
    if let Err(e) = store.append(line.as_bytes()) {
        eprintln!("tole: plugin ledger: {e}");
    }
}
