//! `tole sessions archive` (#1020, step 3 of `docs/session-retention-design.md`,
//! decisions 1 to 8 of its section 12): move whole, settled, old session files out
//! of the sessions directory into a directory the owner names. An entry is never
//! edited, dropped or rewritten; the bytes of a file arrive in the archive as they
//! were, and the source is removed only after a verified copy is durable.
//!
//! Order of one move, under the file's writer lock (`archive_fs` has the pieces):
//! lock (never waits) -> re-check age and state -> copy to a temp name in the
//! destination -> fsync -> compare every byte -> link into place without
//! replacing anything -> fsync the destination directory -> re-check the source
//! is unchanged -> remove the source -> fsync the sessions directory. The source
//! is removed last, so a crash leaves the whole source, or the whole verified
//! copy, or both; never neither. The `<id>.jsonl.lock` sidecar stays: unlinking
//! a flock file others may hold open is a race (a writer on the old inode and
//! one on a new inode would both hold "the" lock). A rerun after a crash between the
//! link and the unlink finds the final file, and finishes the move only when it is
//! byte for byte the source; otherwise it refuses.
//!
//! Unstable and for the CLI host only: hidden from the docs. `Step`, `Hook` and
//! `move_one` are public only so that `tests/sessions_archive` can inject a crash.
#![doc(hidden)]

use super::archive_check::{
    ident, multi_linked, private_dir, safe_parent, same_file, same_handles, same_inode,
};
use super::size::human;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tole_core::state::Pc;
use tole_core::storage::archive_fs::{self as fs_, Snapshot};
use tole_core::storage::{JsonlStorage, Storage, StorageError};

/// The steps of one move, in order. The hook of [`run`] is called before each,
/// and an `Err` from it ends the move on the spot, with no clean-up: a test of
/// a crash at that point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Copy,
    Verify,
    Publish,
    /// The copy is linked into place; its temp name still exists.
    Linked,
    SyncDestination,
    /// The final file was compared and is about to be fsynced.
    SyncCopy,
    RemoveSource,
    SyncSource,
}

pub type Hook<'a> = &'a mut dyn FnMut(Step) -> io::Result<()>;

pub struct Opts<'a> {
    pub sessions_dir: &'a Path,
    pub to: &'a Path,
    pub older_than_days: u64,
    pub execute: bool,
    pub now: SystemTime,
}

/// What happened to, or would happen to, one file.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Would,
    /// The verified copy is already in the archive: the source would only be removed.
    WouldFinish,
    Moved {
        warning: Option<String>,
    },
    /// Not moved, by design (not settled, locked, does not replay, ...).
    Skipped(String),
    /// Not moved and something needs the owner (a name taken, an I/O error).
    Failed(String),
}

#[derive(Debug)]
pub struct Row {
    pub id: String,
    pub bytes: u64,
    pub mtime: u64,
    pub outcome: Outcome,
}

#[derive(Debug)]
pub struct Report {
    pub rows: Vec<Row>,
    /// Session files not older than the cutoff (not listed).
    pub newer: usize,
    pub executed: bool,
    pub days: u64,
    pub from: PathBuf,
    pub to: PathBuf,
    pub to_exists: bool,
    /// The sessions directory does not exist: an empty store.
    pub missing: bool,
}

enum Why {
    Skip(String),
    Fail(String),
    /// The final file already is a byte-identical copy: finish the move.
    Finish,
    /// The hook aborted: a simulated crash, nothing is cleaned up.
    Crash,
}

const MULTI: &str = "has more than one hard link (tole makes none; not archived)";

fn fail(e: impl std::fmt::Display) -> Why {
    Why::Fail(e.to_string())
}

pub fn tmp_name(id: &str) -> String {
    format!(".{id}.jsonl.archive-tmp")
}

/// The session files older than `days`, the checks, and (with `execute`) the
/// moves. `Err` for what stops the whole run before any file is looked at.
pub fn run(o: &Opts, hook: Hook) -> Result<Report, String> {
    let dest = fs_::resolve_dest(o.to, o.sessions_dir)?;
    if dest.exists {
        private_dir(&dest.dir)?;
    } else {
        safe_parent(&dest.dir)?;
    }
    let from = match o.sessions_dir.canonicalize() {
        Ok(f) => f,
        // No store yet is an empty store (the destination was checked above).
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let (to, to_exists, days) = (dest.dir, dest.exists, o.older_than_days);
            let from = o.sessions_dir.to_path_buf();
            return Ok(Report {
                rows: vec![],
                newer: 0,
                executed: o.execute,
                days,
                from,
                to,
                to_exists,
                missing: true,
            });
        }
        Err(e) => return Err(e.to_string()),
    };
    let cutoff = o
        .now
        .checked_sub(Duration::from_secs(o.older_than_days.saturating_mul(86400)));
    let rd = fs::read_dir(&from).map_err(|e| format!("cannot list {}: {e}", from.display()))?;
    let (mut found, mut newer) = (Vec::new(), 0);
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(id) = name
            .strip_suffix(".jsonl")
            .filter(|i| tole_core::storage::is_valid_session_id(i))
        else {
            continue; // not a session file: `.lock`, temp files and the rest are never looked at
        };
        let md = e.metadata().ok();
        let (id, bytes) = (id.to_string(), md.as_ref().map_or(0, |m| m.len()));
        let mtime = md.as_ref().and_then(|m| m.modified().ok());
        let secs = mtime
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let row = |outcome| Row {
            id: id.clone(),
            bytes,
            mtime: secs,
            outcome,
        };
        if !e.file_type().is_ok_and(|t| t.is_file()) {
            found.push(row(Outcome::Skipped(
                "not a regular file (a link or a directory)".into(),
            )));
        } else if md.as_ref().is_some_and(multi_linked) {
            found.push(row(Outcome::Skipped(MULTI.into())));
        } else if mtime.is_none() {
            found.push(row(Outcome::Skipped(
                "no readable modification time".into(),
            )));
        } else if cutoff.zip(mtime).is_some_and(|(c, m)| m < c) {
            found.push(row(Outcome::Would));
        } else {
            newer += 1;
        }
    }
    found.sort_by(|a, b| (a.mtime, &a.id).cmp(&(b.mtime, &b.id)));
    let cutoff = cutoff.unwrap_or(SystemTime::UNIX_EPOCH);
    for r in found.iter_mut().filter(|r| r.outcome == Outcome::Would) {
        let path = from.join(format!("{}.jsonl", r.id));
        r.outcome = if o.execute {
            move_one(&path, &r.id, cutoff, &dest.dir, hook)
        } else {
            match judge(&path, &r.id, &dest.dir) {
                Ok(()) => Outcome::Would,
                Err(w) => outcome(w),
            }
        };
    }
    Ok(Report {
        rows: found,
        newer,
        executed: o.execute,
        days: o.older_than_days,
        from,
        to: dest.dir,
        to_exists: dest.exists,
        missing: false,
    })
}

fn outcome(w: Why) -> Outcome {
    match w {
        Why::Skip(s) => Outcome::Skipped(s),
        Why::Fail(s) => Outcome::Failed(s),
        Why::Finish => Outcome::WouldFinish,
        Why::Crash => Outcome::Failed("interrupted".into()),
    }
}

/// The read-only checks, with or without the lock: replays, is settled, and the
/// destination names are free.
fn judge(path: &Path, id: &str, dest: &Path) -> Result<(), Why> {
    let s = JsonlStorage::open_read_only(path)
        .map_err(|e| Why::Skip(format!("does not replay: {e}")))?;
    let pc = s.state().pc;
    if !matches!(pc, Pc::Idle | Pc::Final) {
        return Err(Why::Skip(format!("not settled (state {pc:?})")));
    }
    let taken = |n: String| fs::symlink_metadata(dest.join(n)).is_ok();
    let dst = dest.join(format!("{id}.jsonl"));
    // A leftover temp name that is a hard link of the published file is finishable.
    if taken(tmp_name(id)) && !same_inode(&dest.join(tmp_name(id)), &dst) {
        return Err(Why::Fail(format!(
            "{} exists in the destination: a partial copy of an interrupted run; compare it with the source (cmp '{}' '{}'), delete it by hand if it is not wanted, run again",
            tmp_name(id),
            path.display(),
            dest.join(tmp_name(id)).display()
        )));
    }
    if taken(format!("{id}.jsonl")) {
        return Err(match same_file(path, &dst) {
            Ok(true) => Why::Finish,
            Ok(false) => Why::Fail(format!(
                "{id}.jsonl already exists in the destination and differs from the source; it is not overwritten (compare: cmp '{}' '{}'; then remove what you do not want)",
                path.display(),
                dst.display()
            )),
            Err(e) => fail(format!("{id}.jsonl already exists in the destination: {e}")),
        });
    }
    Ok(())
}

/// One file, all of it under its writer lock; `run` calls this for each. A
/// file that is not settled, not old enough or locked is `Skipped`.
pub fn move_one(path: &Path, id: &str, cutoff: SystemTime, dest: &Path, hook: Hook) -> Outcome {
    let lock = match fs_::try_lock_session(path) {
        Ok(l) => l,
        Err(e @ StorageError::Locked { .. }) => return Outcome::Skipped(format!("locked: {e}")),
        Err(e) => return Outcome::Failed(format!("cannot take the writer lock: {e}")),
    };
    let r = locked_move(path, id, cutoff, dest, hook);
    drop(lock);
    match r {
        Ok(warning) => Outcome::Moved { warning },
        Err(w) => outcome(w),
    }
}

/// Everything between taking and dropping the writer lock.
fn locked_move(
    path: &Path,
    id: &str,
    cutoff: SystemTime,
    dest: &Path,
    hook: Hook,
) -> Result<Option<String>, Why> {
    let lst = fs::symlink_metadata(path).map_err(fail)?;
    if !lst.is_file() {
        return Err(Why::Skip("not a regular file".into()));
    }
    let mut src = File::open(path).map_err(fail)?;
    let meta = src.metadata().map_err(fail)?;
    let snap = Snapshot::of(&meta).map_err(fail)?;
    if Snapshot::of(&lst).map_err(fail)? != snap {
        return Err(Why::Skip("changed while it was opened".into()));
    }
    if snap.mtime >= cutoff {
        return Err(Why::Skip("written since the listing".into()));
    }
    if multi_linked(&meta) {
        return Err(Why::Skip(MULTI.into()));
    }
    let finish = match judge(path, id, dest) {
        Ok(()) => false,
        Err(Why::Finish) => true,
        Err(w) => return Err(w),
    };
    let (tmp, dst) = (dest.join(tmp_name(id)), dest.join(format!("{id}.jsonl")));
    let mut step = |s| hook(s).map_err(|_| Why::Crash);
    let (mut leftover, mut copy) = (false, None);
    if !finish {
        fs_::ensure_dest(dest).map_err(|e| fail(format!("destination {}: {e}", dest.display())))?;
        step(Step::Copy)?;
        if let Err(e) = fs_::copy_to_temp(&mut src, &meta, &snap, &tmp) {
            if e.kind() != io::ErrorKind::AlreadyExists {
                let _ = fs::remove_file(&tmp); // ours: created by this call
            }
            return Err(fail(format!("copying: {e}")));
        }
        let staged = (|| -> Result<(bool, _), Why> {
            step(Step::Verify)?;
            fs_::verify(&mut src, &snap, &tmp).map_err(fail)?;
            let verified = ident(&fs::symlink_metadata(&tmp).map_err(fail)?);
            step(Step::Publish)?;
            let linked = fs_::link_with(&|a, b| fs::hard_link(a, b), &tmp, &dst).map_err(fail)?;
            step(Step::Linked)?;
            Ok((linked && fs::remove_file(&tmp).is_err(), verified))
        })();
        match staged {
            Ok((l, c)) => (leftover, copy) = (l, Some(c)),
            Err(w) => {
                if matches!(w, Why::Fail(_)) {
                    let _ = fs::remove_file(&tmp);
                }
                return Err(w);
            }
        }
    }
    let kept = |e: String| {
        Why::Fail(format!(
            "{e}; the verified copy {} is in place and the source is kept",
            dst.display()
        ))
    };
    step(Step::SyncDestination)?;
    // The file that is compared, synced and checked is the one opened here, not a name.
    let mut df = File::open(&dst).map_err(|e| kept(e.to_string()))?;
    let dm = df.metadata().map_err(|e| kept(e.to_string()))?;
    let not_copy = || {
        fail(format!(
            "the final name {} is not the verified copy; the source is kept",
            dst.display()
        ))
    };
    if !dm.is_file() || dm.len() != snap.len || copy.is_some_and(|c| c != ident(&dm)) {
        return Err(not_copy());
    }
    step(Step::SyncCopy)?;
    df.sync_all()
        .map_err(|e| kept(format!("cannot fsync the copy: {e}")))?;
    if finish {
        let _ = fs::remove_file(&tmp); // judge saw it is a link of the final file
    }
    fs_::sync_dir(dest).map_err(|e| kept(format!("cannot fsync the destination: {e}")))?;
    let now = fs::symlink_metadata(path)
        .map_err(|e| kept(e.to_string()))
        .and_then(|m| Snapshot::of(&m).map_err(|e| kept(e.to_string())))?;
    if now != snap {
        return Err(kept("the source changed after the copy".into()));
    }
    // Just before the unlink, the name still is that very file.
    let put = fs::symlink_metadata(&dst).map_err(|e| kept(e.to_string()))?;
    if !put.is_file() || ident(&put) != ident(&dm) {
        return Err(not_copy());
    }
    // The last look: the bytes behind the fsynced handle are still the source's.
    if !same_handles(&mut src, &mut df, snap.len).map_err(fail)? {
        return Err(not_copy());
    }
    step(Step::RemoveSource)?;
    fs::remove_file(path).map_err(|e| kept(format!("cannot remove the source: {e}")))?;
    step(Step::SyncSource)?;
    let synced = path.parent().map_or(Ok(()), fs_::sync_dir);
    let mut warn = Vec::new();
    if finish {
        warn.push(
            "finished a previous move: the identical copy was already in the archive; this run fsynced it before removing the source".to_string(),
        );
    }
    if leftover {
        warn.push(format!(
            "could not remove the temporary name {}",
            tmp.display()
        ));
    }
    if let Err(e) = synced {
        warn.push(format!("cannot fsync the sessions directory: {e}"));
    }
    Ok((!warn.is_empty()).then(|| warn.join("; ")))
}

impl Report {
    pub fn failed(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::Failed(_)))
            .count()
    }

    pub fn render(&self) -> String {
        if self.missing {
            let from = self.from.display();
            return format!("no sessions in {from} (the directory does not exist)\n");
        }
        let mut o = String::new();
        if self.executed {
            o.push_str("tole sessions archive: moving\n");
        } else {
            o.push_str("tole sessions archive: DRY RUN, nothing is moved or changed (add --execute to move)\n");
        }
        o.push_str(&format!("  from: {}\n", self.from.display()));
        let made = if self.to_exists {
            ""
        } else if self.executed {
            if self.to.is_dir() {
                " (created, owner-only)"
            } else {
                " (not created: nothing moved)"
            }
        } else {
            " (created with --execute, owner-only)"
        };
        o.push_str(&format!("  to:   {}{made}\n", self.to.display()));
        o.push_str(&format!(
            "  session files last written more than {} day(s) ago\n",
            self.days
        ));
        let (mut moved, mut skipped, mut bytes) = (0, 0, 0);
        for r in &self.rows {
            let day = super::assemble::civil_from_days((r.mtime / 86400) as i64);
            let (verb, tail) = match &r.outcome {
                Outcome::Would => (
                    "would move",
                    format!("-> {}/{}.jsonl", self.to.display(), r.id),
                ),
                Outcome::WouldFinish => (
                    "would finish",
                    format!(
                        "an identical copy is already at {}/{}.jsonl (a previous move was cut off, or you copied it); --execute fsyncs it, then removes the source",
                        self.to.display(),
                        r.id
                    ),
                ),
                Outcome::Moved { warning } => (
                    "moved",
                    format!(
                        "-> {}/{}.jsonl (verified){}",
                        self.to.display(),
                        r.id,
                        warning
                            .as_ref()
                            .map_or(String::new(), |w| format!(" [{w}]"))
                    ),
                ),
                Outcome::Skipped(s) => ("skip", s.clone()),
                Outcome::Failed(s) => ("FAILED", s.clone()),
            };
            if matches!(
                r.outcome,
                Outcome::Would | Outcome::WouldFinish | Outcome::Moved { .. }
            ) {
                moved += 1;
                bytes += r.bytes;
            } else if matches!(r.outcome, Outcome::Skipped(_)) {
                skipped += 1;
            }
            o.push_str(&format!(
                "{verb:<10} {:<26} {:>10}  {day}  {tail}\n",
                r.id,
                human(r.bytes)
            ));
        }
        let verb = if self.executed { "moved" } else { "would move" };
        o.push_str(&format!(
            "{} session file(s) older than the cutoff: {verb} {moved} ({}), skipped {skipped}, failed {}; {} newer, not listed\n",
            self.rows.len(), human(bytes), self.failed(), self.newer
        ));
        if !self.executed {
            o.push_str("A session open for writing is skipped at --execute (its lock is not probed here). A moved session is no longer found by `tole resume`; point --sessions-dir at the archive to read it.\n");
        }
        o
    }
}
