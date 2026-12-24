//! The trust store file: load, atomic save, and the changes made under its lock.

use crate::config::user_edit::UserConfigLock;
use crate::config::MAX_CONFIG_BYTES;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Store file name under `$CODECORA_HOME/tole/`.
pub const STORE_FILE: &str = "trusted-configs.json";
const STORE_VERSION: u64 = 1;

/// One trusted snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The exact file content that was trusted.
    pub content: String,
    /// Unix seconds when it was trusted.
    pub trusted_at: u64,
}

/// In-memory view of `trusted-configs.json`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Store {
    pub entries: BTreeMap<String, Entry>,
}

#[derive(Serialize)]
struct StoreOut<'a> {
    version: u64,
    entries: &'a BTreeMap<String, Entry>,
}

#[derive(Deserialize)]
struct StoreIn {
    entries: BTreeMap<String, Entry>,
}

/// Trust state of a config file against the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustStatus {
    Trusted,
    NotTrusted,
    /// An entry exists but the content differs.
    Changed,
}

/// Store location: `<codecora root>/tole/trusted-configs.json`, the root
/// coming from tole-core's single shared resolver
/// ([`tole_core::paths::tole_data_dir`]: `$CODECORA_HOME`, else
/// `$HOME|$USERPROFILE/.codecora`; empty = unset, relative refused). There
/// is NO fallback to the cwd: a store inside the (possibly hostile) project
/// would defeat the whole point, so an unresolvable home is an error.
pub fn default_store_path() -> Result<PathBuf> {
    tole_core::paths::tole_data_dir()
        .map(|d| d.join(STORE_FILE))
        .ok_or_else(|| anyhow!("cannot locate the trust store: set CODECORA_HOME or HOME"))
}

fn store_err(path: &Path, what: &str) -> anyhow::Error {
    anyhow!(
        "trust store {} {what}; fix or delete it (it is never overwritten automatically)",
        path.display()
    )
}

/// Read the store. Missing file = empty store; unreadable / corrupt /
/// unsupported-version = hard error naming the file (never overwritten).
pub fn load_store(path: &Path) -> Result<Store> {
    let raw = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Store::default()),
        Err(e) => return Err(store_err(path, &format!("is unreadable ({e})"))),
    };
    let v: serde_json::Value = serde_json::from_slice(&raw)
        .map_err(|e| store_err(path, &format!("is not valid JSON ({e})")))?;
    match v.get("version").and_then(|x| x.as_u64()) {
        Some(STORE_VERSION) => {}
        Some(n) => {
            return Err(store_err(
                path,
                &format!("has unsupported version {n} (this tole understands {STORE_VERSION})"),
            ))
        }
        None => return Err(store_err(path, "has no numeric `version`")),
    }
    let parsed: StoreIn = serde_json::from_value(v)
        .map_err(|e| store_err(path, &format!("has an invalid shape ({e})")))?;
    Ok(Store {
        entries: parsed.entries,
    })
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Atomic write: temp file in the same directory (0600) + rename; the
/// directory is created as needed and set to 0700. A failed write leaves
/// no temp file behind.
pub fn save_store(path: &Path, store: &Store) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("cannot restrict {}", dir.display()))?;
    }
    let body = serde_json::to_vec_pretty(&StoreOut {
        version: STORE_VERSION,
        entries: &store.entries,
    })?;
    let n = TMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let tmp = dir.join(format!(".{STORE_FILE}.tmp.{}.{n}", std::process::id()));
    let write = || -> std::io::Result<()> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(&body)?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        anyhow!("cannot write trust store {}: {e}", path.display())
    })
}

/// Map key for a project directory / explicit file.
pub(super) fn key_str(key: &Path) -> String {
    key.to_string_lossy().into_owned()
}

/// Trusted iff an entry exists AND its content is byte-identical.
pub fn status(store_path: &Path, key: &Path, content: &str) -> Result<TrustStatus> {
    let store = load_store(store_path)?;
    Ok(match store.entries.get(&key_str(key)) {
        None => TrustStatus::NotTrusted,
        Some(e) if e.content.as_bytes() == content.as_bytes() => TrustStatus::Trusted,
        Some(_) => TrustStatus::Changed,
    })
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// One change of the store, read and written under the same exclusive lock
/// (`trusted-configs.json.lock`, see [`UserConfigLock`]): without it a `record`
/// that loaded the store before a concurrent [`remove`] would write the removed
/// entry back, and a revoked trust would return silently.
fn change<T>(store_path: &Path, f: impl FnOnce(&mut Store) -> T) -> Result<T> {
    let _lock = UserConfigLock::acquire(store_path)?;
    let mut store = load_store(store_path)?;
    let out = f(&mut store);
    save_store(store_path, &store)?;
    Ok(out)
}

/// Record `content` as trusted for `key` (replacing any older snapshot).
pub fn record(store_path: &Path, key: &Path, content: &str) -> Result<()> {
    if content.len() as u64 > MAX_CONFIG_BYTES {
        bail!(
            "config is larger than the {} KiB limit; refusing to store it",
            MAX_CONFIG_BYTES / 1024
        );
    }
    let entry = Entry {
        content: content.to_string(),
        trusted_at: now_secs(),
    };
    change(store_path, |store| {
        store.entries.insert(key_str(key), entry);
    })
}

/// Remove the entry for `key`; `Ok(false)` when there was none (the store
/// is then not touched).
pub fn remove(store_path: &Path, key: &Path) -> Result<bool> {
    if !load_store(store_path)?.entries.contains_key(&key_str(key)) {
        return Ok(false);
    }
    change(store_path, |store| {
        store.entries.remove(&key_str(key)).is_some()
    })
}
