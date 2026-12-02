//! The check of a watch job (#1392): what is looked at, and how it is turned
//! into a fingerprint. Nothing here keeps content: a file is hashed, a folder
//! is a sorted listing of names, sizes and times that is hashed, a command's
//! raw stdout is hashed (over the 1 MiB cap the check fails, like a file over
//! its cap).
//!
//! A `file` or `folder` target is a path RELATIVE to the job's workdir and is
//! resolved inside it, by the rule of the `file:` delivery target
//! ([`super::deliver`]): no absolute path, no `..`, the parent directory is
//! canonicalized and must stay inside the canonical workdir, and a final
//! component that is a symlink is refused. A file is read with
//! `read_plain_file` (no symlink, regular files only, capped). A folder is
//! walked with `lstat` and never through a symlink.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use tole_core::cancel::CancelToken;
use tole_core::delegation_report::read_plain_file;
use tole_core::discussion::sha256_hex;
use tole_core::ledger::{Job, RunStatus};

use super::watch::{Kind, Spec};
use super::{field, script};

/// Largest file a `file` watch reads (bytes).
pub const FILE_CAP: u64 = 16 << 20;
/// Most entries a `folder` watch lists; over it the check fails.
pub const MAX_ENTRIES: usize = 5000;
/// Top-level entries of a watched folder that are not listed: an agent run
/// writes its session under `<workdir>/.tole`, and a watch of `.` would fire
/// itself.
const SKIPPED: [&str; 2] = [".tole", ".git"];

/// What one check saw.
#[derive(Debug, Clone, Default)]
pub struct Observed {
    /// Hash of the kind and the resolved target: a different target is a new
    /// baseline, never a change.
    pub key: String,
    /// SHA-256 of what was looked at.
    pub fp: String,
    /// File size, stdout length or entry count.
    pub size: u64,
    /// A folder's listing: relative name to `kind:size:mtime_ns`.
    pub entries: BTreeMap<String, String>,
}

/// Looks at the target of `spec`. `Err` is the reason the check failed.
pub fn observe(
    job: &Job,
    spec: &Spec,
    cron_dir: &Path,
    cancel: &CancelToken,
) -> Result<Observed, String> {
    let key = |what: &str| {
        sha256_hex(format!("{}\0{what}", spec.kind.as_str()).as_bytes())[..16].to_string()
    };
    match spec.kind {
        Kind::Command => {
            let argv = tole_core::run_command::RunCommandTool::split_argv(&spec.target)?;
            if argv.is_empty() {
                return Err("the command is empty".into());
            }
            let out = script::run_argv(job, &argv, cron_dir, cancel);
            if out.status != RunStatus::Ok {
                return Err(out.error.unwrap_or_else(|| {
                    format!("the command exited with code {:?}", out.exit_code)
                }));
            }
            // A change past the cap would be invisible: a failed check.
            if out.raw.len > script::MAX_OUTPUT {
                return Err(format!(
                    "output over the {} MiB cap",
                    script::MAX_OUTPUT >> 20
                ));
            }
            Ok(Observed {
                key: key(&spec.target),
                fp: out.raw.sha256,
                size: out.raw.len as u64,
                ..Observed::default()
            })
        }
        Kind::File => {
            let path = resolve(job, spec)?;
            let bytes = read_plain_file(&path, FILE_CAP)
                .map_err(|e| format!("{}: {e}", spec.target))?
                .ok_or_else(|| format!("{}: does not exist", spec.target))?;
            Ok(Observed {
                key: key(&path.display().to_string()),
                fp: sha256_hex(&bytes),
                size: bytes.len() as u64,
                ..Observed::default()
            })
        }
        Kind::Folder => {
            let path = resolve(job, spec)?;
            let entries = walk(&path).map_err(|e| format!("{}: {e}", spec.target))?;
            let listing: String = entries.iter().map(|(n, v)| format!("{n}\0{v}\n")).collect();
            Ok(Observed {
                key: key(&path.display().to_string()),
                fp: sha256_hex(listing.as_bytes()),
                size: entries.len() as u64,
                entries,
            })
        }
    }
}

/// True when a relative target is only plain components (no root, no `..`).
pub fn plain_relative(target: &str) -> bool {
    !target.is_empty()
        && !target.contains('\0')
        && Path::new(target)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// True when the relative path `inner` is `outer` or lies under it (`.` holds
/// every path).
pub fn within(outer: &str, inner: &str) -> bool {
    fn parts(p: &str) -> Vec<Component<'_>> {
        Path::new(p)
            .components()
            .filter(|c| matches!(c, Component::Normal(_)))
            .collect()
    }
    parts(inner).starts_with(&parts(outer))
}

/// The target inside the job's workdir, canonical, never a symlink.
fn resolve(job: &Job, spec: &Spec) -> Result<PathBuf, String> {
    let rel = spec.target.as_str();
    let workdir = field(job, "workdir").filter(|w| !w.is_empty());
    let workdir = workdir.ok_or("the job has no workdir")?;
    if !plain_relative(rel) {
        return Err(format!(
            "{rel}: must be a path inside the workdir (no `..`, not absolute)"
        ));
    }
    let root = Path::new(workdir)
        .canonicalize()
        .map_err(|e| format!("workdir {workdir}: {e}"))?;
    let joined: PathBuf = Path::new(rel)
        .components()
        .filter(|c| !matches!(c, Component::CurDir))
        .fold(root.clone(), |p, c| p.join(c));
    // `.` names the workdir itself (a folder only).
    if joined == root {
        return if spec.kind == Kind::Folder {
            Ok(root)
        } else {
            Err(format!("{rel}: names no file"))
        };
    }
    let parent = joined
        .parent()
        .unwrap_or(&root)
        .canonicalize()
        .map_err(|e| format!("{rel}: {e}"))?;
    // Re-checked after canonicalize: a symlinked directory may lead out.
    if !parent.starts_with(&root) {
        return Err(format!("{rel}: resolves outside the workdir"));
    }
    let path = parent.join(
        joined
            .file_name()
            .ok_or_else(|| format!("{rel}: names no file"))?,
    );
    match std::fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_symlink() => Err(format!("{rel}: is a symlink")),
        Ok(m) if spec.kind == Kind::Folder && !m.is_dir() => {
            Err(format!("{rel}: is not a directory"))
        }
        Ok(_) => Ok(path),
        Err(e) => Err(format!("{rel}: {e}")),
    }
}

/// The map key of a file name: the name itself when it is UTF-8, else `\0`
/// and its bytes escaped (a name has no NUL, so the two never collide, and
/// `a\xff` and `a\xfe` stay two entries).
fn name_key(n: &std::ffi::OsStr) -> String {
    if let Some(s) = n.to_str() {
        return s.to_string();
    }
    #[cfg(unix)]
    let raw = std::os::unix::ffi::OsStrExt::as_bytes(n).to_vec();
    #[cfg(not(unix))]
    let raw = n.to_string_lossy().into_owned().into_bytes();
    format!("\0{}", raw.escape_ascii())
}

/// Every entry under `root`, by relative name, from `lstat` only: a symlink
/// is listed as a link and never followed. A directory or entry that cannot be
/// read is listed as `unreadable` (the target itself must be readable). A
/// top-level [`SKIPPED`] entry is left out. More than [`MAX_ENTRIES`] fails.
fn walk(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let read = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) if !prefix.is_empty() => {
                out.insert(prefix.trim_end_matches('/').into(), "d:unreadable".into());
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        for entry in read {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = format!("{prefix}{}", name_key(&entry.file_name()));
            if prefix.is_empty() && SKIPPED.iter().any(|s| *s == name) {
                continue;
            }
            // `DirEntry::metadata` does not follow a symlink.
            let Ok(md) = entry.metadata() else {
                out.insert(name, "unreadable".into());
                continue;
            };
            let ft = md.file_type();
            let (kind, size) = match () {
                () if ft.is_dir() => ('d', 0),
                () if ft.is_symlink() => ('l', 0),
                () if ft.is_file() => ('f', md.len()),
                () => ('o', 0),
            };
            let mtime = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            if out.len() >= MAX_ENTRIES {
                return Err(format!("more than {MAX_ENTRIES} entries"));
            }
            let mtime = if kind == 'd' { 0 } else { mtime };
            out.insert(name.clone(), format!("{kind}:{size}:{mtime}"));
            if kind == 'd' {
                stack.push((entry.path(), format!("{name}/")));
            }
        }
    }
    Ok(out)
}
