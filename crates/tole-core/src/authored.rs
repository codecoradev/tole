//! The authored-file ledger and its single use (#1491, slice 2).
//!
//! RC-1 refuses a recursive `rm` whose target is absolute, `~`-rooted or
//! climbs out of the working directory. One narrow exception: a recursive `rm`
//! whose EVERY target is a file or directory this session itself created is
//! let through to the normal approval gate (a `run_command` call is `Write`
//! and allowlistable) instead of being refused. Everything else RC-1 does is
//! untouched; a command that is not exactly that shape stays refused.
//!
//! The ledger is harness-internal: process memory behind the session's
//! registry, written only by [`Authored`] (the decorator the host puts on the
//! file tools) and by nothing a tool call can reach, so the model cannot add to
//! it. It records only what `write_file` CREATED (a path that did not exist
//! before the call, and the directories the call made on the way), by canonical
//! path plus device, inode and birth time (a file system with no birth time
//! records nothing, so the exception never applies there), and an `edit_file` of an already recorded file
//! re-records the new inode. A pre-existing file, a file another session or
//! process made, a file made through `run_command` and a symlink are never in
//! it. A directory target is covered only when it is recorded itself and every
//! entry below it (walked without following links, bounded) is recorded and
//! still has the recorded identity. It is lost with the process: a resumed
//! session starts empty, so it can only refuse more.
//!
//! Residual: the check and the `rm` are not atomic. A process that can write
//! into a recorded directory between them (a detached job of the same session)
//! can add a file the walk did not see; the approval gate is the control for
//! that, as it is for every other command.

use crate::scratch::SessionScope;
use crate::tool::{Risk, Tool};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Most entries the ledger keeps, and most entries one directory walk visits.
const MAX_ENTRIES: usize = 2000;
/// Deepest directory nesting a walk follows. `rm`-only: the walk runs from
/// `covers_tree`, which only the `rm` clear path reaches.
#[cfg(feature = "shell-tools")]
const MAX_DEPTH: usize = 16;
/// Most targets one `rm` may name to be considered.
#[cfg(feature = "shell-tools")]
const MAX_TARGETS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(unix), allow(dead_code))]
struct Id {
    dir: bool,
    dev: u64,
    ino: u64,
    /// The birth time where the file system keeps one: an inode number is
    /// reused after a delete, the pair (inode, birth) practically is not.
    born: Option<std::time::SystemTime>,
}

/// What `p` is now: a regular file or a directory (never a link), by identity.
#[cfg(unix)]
fn identity(p: &Path) -> Option<Id> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::symlink_metadata(p).ok()?;
    let t = m.file_type();
    (t.is_file() || t.is_dir()).then(|| Id {
        dir: t.is_dir(),
        dev: m.dev(),
        ino: m.ino(),
        born: m.created().ok(),
    })
}

/// No inode identity off Unix: nothing is ever covered there.
#[cfg(not(unix))]
fn identity(_: &Path) -> Option<Id> {
    None
}

/// The files and directories one session created, by canonical path.
#[derive(Debug, Default)]
pub struct Ledger {
    entries: Mutex<HashMap<PathBuf, Id>>,
}

impl Ledger {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Id>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Record what is at the canonical path `p` now (the host calls this only
    /// right after a tool created or rewrote it). Without a birth time the
    /// identity could match a foreign file after inode reuse, so nothing is
    /// recorded: the exception then never applies (fail closed).
    fn record(&self, p: &Path) {
        let Some(id) = identity(p).filter(|i| i.born.is_some()) else {
            return;
        };
        let mut m = self.map();
        if m.len() < MAX_ENTRIES || m.contains_key(p) {
            m.insert(p.to_path_buf(), id);
        }
    }

    fn forget_tree(&self, p: &Path) {
        self.map().retain(|k, _| !k.starts_with(p));
    }

    /// `p` is recorded, has a birth time and is still the thing that was
    /// recorded. An entry whose path is gone or holds something else is
    /// pruned with everything below it: it can never match again.
    fn covers(&self, p: &Path) -> bool {
        let now = identity(p);
        let mut m = self.map();
        match m.get(p).copied() {
            Some(rec) if Some(rec) == now && rec.born.is_some() => true,
            Some(_) => {
                m.retain(|k, _| !k.starts_with(p));
                false
            }
            None => false,
        }
    }

    /// `p` is covered and, for a directory, so is everything below it.
    /// `rm`-only (reached from the clear path in run_command).
    #[cfg(feature = "shell-tools")]
    fn covers_tree(&self, p: &Path) -> bool {
        let (mut stack, mut seen) = (vec![(p.to_path_buf(), 0usize)], 0usize);
        while let Some((q, depth)) = stack.pop() {
            seen += 1;
            if seen > MAX_ENTRIES || depth > MAX_DEPTH || !self.covers(&q) {
                return false;
            }
            if identity(&q).is_some_and(|i| i.dir) {
                let Ok(rd) = std::fs::read_dir(&q) else {
                    return false;
                };
                for e in rd {
                    let Ok(e) = e else { return false };
                    stack.push((q.join(e.file_name()), depth + 1));
                }
            }
        }
        true
    }
}

/// `p` with its directory resolved through symlinks and its last component
/// kept as written (a link there is the link, not its target).
fn leaf(p: &Path) -> Option<PathBuf> {
    let name = p.file_name()?;
    Some(p.parent()?.canonicalize().ok()?.join(name))
}

/// The targets of `argv` when it is exactly a recursive `rm` of things this
/// session created, resolved (canonical directory, last component kept); `None`
/// otherwise. Only the bare name `rm`, only the flags `-r -R -f -v` (alone or
/// clustered), `--recursive --force --verbose` and `--`; every target is a
/// plain path (no glob character, no `~`, no `..`, no NUL) relative to `cwd` or
/// absolute, that the ledger covers in full.
#[cfg(feature = "shell-tools")]
pub(crate) fn rm_targets(argv: &[String], cwd: &Path, ledger: &Ledger) -> Option<Vec<PathBuf>> {
    let (prog, args) = argv.split_first()?;
    if prog != "rm" {
        return None;
    }
    let (mut targets, mut flags_done) = (Vec::new(), false);
    for a in args {
        if !flags_done && a == "--" {
            flags_done = true;
        } else if !flags_done && a.starts_with('-') {
            let short = a.len() > 1 && !a.starts_with("--");
            let known = matches!(a.as_str(), "--recursive" | "--force" | "--verbose")
                || (short && a[1..].chars().all(|c| "rRfv".contains(c)));
            if !known {
                return None;
            }
        } else {
            targets.push(a);
        }
    }
    if targets.is_empty() || targets.len() > MAX_TARGETS {
        return None;
    }
    targets
        .into_iter()
        .map(|t| {
            let plain = !t.is_empty()
                && !t.starts_with('~')
                && !t.contains(['\0', '*', '?', '[', ']', '{', '}'])
                && Path::new(t).components().all(|c| {
                    matches!(
                        c,
                        Component::Normal(_) | Component::RootDir | Component::CurDir
                    )
                });
            let l = leaf(&cwd.join(t)).filter(|_| plain)?;
            ledger.covers_tree(&l).then_some(l)
        })
        .collect()
}

/// Forget what a cleared `rm` may have removed (an entry must never outlive
/// its file: an inode can be reused).
#[cfg(feature = "shell-tools")]
pub(crate) fn forget(ledger: &Ledger, targets: &[PathBuf]) {
    targets.iter().for_each(|t| ledger.forget_tree(t));
}

/// Tool decorator for the file tools: runs the wrapped tool unchanged and,
/// on SUCCESS, keeps the session's [`Ledger`] (see the module text). Every
/// other tool name passes through. Never fails a tool.
pub struct Authored {
    inner: Box<dyn Tool>,
    root: PathBuf,
    scope: OnceLock<Arc<SessionScope>>,
}

impl Authored {
    /// `root` is the jail root of the wrapped file tool.
    pub fn new(inner: Box<dyn Tool>, root: PathBuf) -> Self {
        Self {
            inner,
            root,
            scope: OnceLock::new(),
        }
    }

    /// `path` as the file tools read it, joined to the root: relative, or
    /// absolute under it, and plain names only (no `..`).
    fn target(&self, path: &str) -> Option<PathBuf> {
        let rel = crate::file_tools::within_workspace(&self.root, path)?;
        let plain = rel.components().all(|c| matches!(c, Component::Normal(_)));
        plain.then(|| self.root.join(rel))
    }

    /// The canonical leaf of `t`, when it lies inside the canonical root.
    fn inside(&self, t: &Path) -> Option<PathBuf> {
        let (l, root) = (leaf(t)?, self.root.canonicalize().ok()?);
        l.starts_with(root).then_some(l)
    }
}

impl Tool for Authored {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn risk(&self) -> Risk {
        self.inner.risk()
    }
    fn is_poll(&self) -> bool {
        self.inner.is_poll()
    }
    fn describe(&self, input: &Value) -> String {
        self.inner.describe(input)
    }
    fn approval_target(&self, input: &Value) -> Option<String> {
        self.inner.approval_target(input)
    }
    fn action_summary(&self, input: &Value) -> Option<crate::action_summary::ActionSummary> {
        self.inner.action_summary(input)
    }
    fn summary(&self) -> String {
        self.inner.summary()
    }
    fn spec(&self) -> Option<Value> {
        self.inner.spec()
    }
    fn bind_session(&self, scope: &Arc<SessionScope>) {
        let _ = self.scope.set(scope.clone());
        self.inner.bind_session(scope);
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        let name = self.inner.name();
        let ledger = self.scope.get().map(|s| s.ledger());
        let target = input["path"].as_str().and_then(|p| self.target(p));
        let (Some(ledger), Some(target), true) = (
            ledger,
            target,
            matches!(name, "write_file" | "edit_file" | "delete_file"),
        ) else {
            return self.inner.execute(input);
        };
        // What a `write_file` will make: the missing tail of the path, outermost first.
        let mut made = Vec::new();
        let mut cur = Some(target.as_path());
        while let Some(c) = cur.filter(|c| {
            std::fs::symlink_metadata(c).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        }) {
            made.insert(0, c.to_path_buf());
            cur = c.parent();
        }
        let before = self.inside(&target);
        let ours = before.clone().filter(|l| ledger.covers(l));
        let out = self.inner.execute(input)?;
        match name {
            "write_file" => made
                .iter()
                .filter_map(|m| self.inside(m))
                .for_each(|l| ledger.record(&l)),
            // The rewrite put a new inode in place: keep only a file that was already ours.
            "edit_file" => ours.iter().for_each(|l| ledger.record(l)),
            _ => before.iter().for_each(|l| ledger.forget_tree(l)),
        }
        Ok(out)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// An entry without a birth time never covers anything (inode reuse could
    /// otherwise match a foreign file), whatever the file system says now.
    #[test]
    fn an_entry_without_a_birth_time_never_covers() {
        let dir = crate::test_dir::TestDir::new("authored-nobirth");
        let (f, ledger) = (dir.join("f"), Ledger::default());
        std::fs::write(&f, "x").unwrap();
        let unborn = Id {
            born: None,
            ..identity(&f).unwrap()
        };
        ledger.map().insert(f.clone(), unborn);
        assert!(!ledger.covers(&f));
        assert!(ledger.map().is_empty(), "the unusable entry is pruned");
        ledger.map().insert(f.clone(), unborn);
        #[cfg(feature = "shell-tools")]
        {
            let argv = ["rm".to_owned(), "-rf".to_owned(), f.display().to_string()];
            assert!(rm_targets(&argv, &dir, &ledger).is_none());
        }
    }
}
