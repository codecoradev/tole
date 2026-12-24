//! The one place that decides where the CodeCora home lives (#344).
//!
//! Skills, the update-check cache and the project-config trust store all
//! live under `<root>/tole/`. The root is attacker-relevant: a root that
//! resolves against the current directory would land inside a possibly
//! cloned, untrusted project. So the rules are strict and shared:
//!
//! * root = `$CODECORA_HOME`, else `$HOME` (or `$USERPROFILE`) joined with
//!   `.codecora`;
//! * an EMPTY variable counts as unset;
//! * a RELATIVE root is refused (unresolvable), never joined to the cwd;
//! * there is NO cwd fallback — unresolvable is `None` and callers skip the
//!   feature (or error) instead of guessing.
//!
//! Only reads the environment; no new dependency, no I/O.

use std::path::PathBuf;

/// The CodeCora root directory (`$CODECORA_HOME`, else
/// `$HOME|$USERPROFILE/.codecora`), or `None` when it cannot be resolved
/// to an absolute path. Never falls back to the current directory.
pub fn codecora_root() -> Option<PathBuf> {
    resolve_root(
        std::env::var("CODECORA_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
        std::env::var("USERPROFILE").ok().as_deref(),
    )
}

/// The tole data directory: `<root>/tole`. `None` when the root is
/// unresolvable (see [`codecora_root`]).
pub fn tole_data_dir() -> Option<PathBuf> {
    codecora_root().map(|r| r.join("tole"))
}

/// `p` made absolute and symlink-free as far as it exists: the longest
/// existing ancestor is canonicalized and the rest appended.
pub(crate) fn canon_lenient(p: &std::path::Path) -> PathBuf {
    let mut tail = Vec::new();
    let mut cur = p;
    loop {
        if let Ok(c) = cur.canonicalize() {
            return tail.iter().rev().fold(c, |acc, n| acc.join(n));
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_owned());
                cur = parent;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// True when a file-tool jail at `workspace` and `data_dir` overlap: the
/// workspace holds the data dir (tole started in `~`), or is inside it.
/// File tools in such a jail could write owner-only records (#684).
pub fn jail_overlaps(workspace: &std::path::Path, data_dir: &std::path::Path) -> bool {
    let (w, d) = (canon_lenient(workspace), canon_lenient(data_dir));
    d.starts_with(&w) || w.starts_with(&d)
}

fn resolve_root(
    codecora_home: Option<&str>,
    home: Option<&str>,
    userprofile: Option<&str>,
) -> Option<PathBuf> {
    fn set(v: Option<&str>) -> Option<&str> {
        v.filter(|s| !s.is_empty())
    }
    let root = match set(codecora_home) {
        Some(c) => PathBuf::from(c),
        None => PathBuf::from(set(home).or_else(|| set(userprofile))?).join(".codecora"),
    };
    root.is_absolute().then_some(root)
}

/// The home directory of the account this process runs as, from the passwd
/// database, NOT from `$HOME`: a process started by a sandboxed command can
/// inherit a `HOME` pointing at state that command wrote. The `git` tool uses
/// it for the owner's global git config (`~/.gitconfig`) and the sandbox plan
/// refuses to grant a directory that holds it ([`crate::sandbox::check_grant`]).
/// `None` when the account has no passwd entry, and on non-unix hosts (the
/// command sandbox is Linux only, so no consumer is on there).
#[cfg(unix)]
#[allow(unsafe_code)] // SAFETY: getpwuid_r with a caller-owned buffer; see the blocks.
pub fn account_home() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; 1024];
    loop {
        // SAFETY: `pwd` and `buf` outlive the call; getpwuid_r writes only
        // into them and sets `result` to null or to `&mut pwd`.
        let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let rc = unsafe {
            libc::getpwuid_r(
                libc::geteuid(),
                &mut pwd,
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut result,
            )
        };
        if rc == libc::ERANGE && buf.len() < 1 << 20 {
            let n = buf.len() * 2;
            buf.resize(n, 0);
            continue;
        }
        if rc != 0 || result.is_null() || pwd.pw_dir.is_null() {
            return None;
        }
        // SAFETY: pw_dir is a NUL-terminated string inside `buf`.
        let dir = unsafe { std::ffi::CStr::from_ptr(pwd.pw_dir) };
        let dir = std::path::Path::new(std::ffi::OsStr::from_bytes(dir.to_bytes()));
        return dir.is_absolute().then(|| dir.to_path_buf());
    }
}

/// See the unix version: no passwd lookup here, and no command sandbox.
#[cfg(not(unix))]
pub fn account_home() -> Option<PathBuf> {
    None
}

/// Serializes tests that touch the process environment (CODECORA_HOME /
/// HOME / USERPROFILE) and restores the previous values afterwards.
#[cfg(test)]
pub(crate) fn with_env<R>(vars: &[(&str, Option<&str>)], f: impl FnOnce() -> R) -> R {
    use std::sync::Mutex;
    static ENV_LOCK: Mutex<()> = Mutex::new(());
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved: Vec<(String, Option<std::ffi::OsString>)> = vars
        .iter()
        .map(|(k, _)| (k.to_string(), std::env::var_os(k)))
        .collect();
    for (k, v) in vars {
        match v {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        }
    }
    // Restore even if `f` panics, so a failed assertion cannot leak env.
    struct Restore(Vec<(String, Option<std::ffi::OsString>)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            for (k, v) in &self.0 {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
    }
    let _r = Restore(saved);
    f()
}

#[cfg(test)]
#[path = "../tests/unit/paths_tests.rs"]
mod tests;
