//! Helpers of the `tole sessions archive` tests.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tole_cli::session::archive::{run, Opts, Report, Step};
use tole_core::entry::{EntryType, NewEntry};
use tole_core::register::RegisterWrite;
use tole_core::state::{Pc, StateTransition};
use tole_core::storage::{Commit, JsonlStorage, Storage};

pub const DAY: u64 = 86400;

/// A session file: `Idle` (or `Final` with a settled answer, or `Planning`),
/// with some bytes in it.
pub fn session(dir: &Path, id: &str, pc: Pc) {
    fs::create_dir_all(dir).unwrap();
    let mut s = JsonlStorage::create(dir, id, None).unwrap();
    let note = RegisterWrite::set(
        "fact",
        "note",
        serde_json::json!({"text": "x".repeat(3000)}),
    );
    s.commit(Commit::new().register(note)).unwrap();
    let msg = |role: &str| {
        NewEntry::root(
            EntryType::new(EntryType::MESSAGE),
            serde_json::json!({"role": role, "text": "hi"}),
        )
    };
    let steps: &[Pc] = match pc {
        Pc::Idle => &[],
        Pc::Planning => &[Pc::Planning],
        _ => &[Pc::Planning, Pc::Final],
    };
    for to in steps {
        let seq = s.state().seq;
        let mut c = Commit::new().transition(StateTransition::from(seq, *to));
        if *to == Pc::Planning {
            c = c.entry(msg("user"));
        } else {
            c = c.entry(msg("assistant"));
        }
        s.commit(c).unwrap();
    }
}

pub fn file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.jsonl"))
}

pub fn age(path: &Path, days: u64) {
    let t = SystemTime::now() - Duration::from_secs(days * DAY);
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

/// An old settled session of the default kind.
pub fn old(dir: &Path, id: &str, days: u64) {
    session(dir, id, Pc::Idle);
    age(&file(dir, id), days);
}

/// Everything below `dir`: kind, mode, mtime and content.
pub type Snap = BTreeMap<String, (bool, u32, SystemTime, Vec<u8>)>;
pub fn snap(dir: &Path) -> Snap {
    fn walk(d: &Path, base: &Path, out: &mut Snap) {
        for e in fs::read_dir(d).unwrap().flatten() {
            let (p, m) = (e.path(), fs::symlink_metadata(e.path()).unwrap());
            let rel = p.strip_prefix(base).unwrap().display().to_string();
            let body = if m.is_file() {
                fs::read(&p).unwrap()
            } else {
                vec![]
            };
            out.insert(
                rel,
                (
                    m.is_dir(),
                    m.permissions().mode(),
                    m.modified().unwrap(),
                    body,
                ),
            );
            if m.is_dir() {
                walk(&p, base, out);
            }
        }
    }
    let mut out = Snap::new();
    walk(dir, dir, &mut out);
    out
}

/// An archive directory the command accepts (owner-only, like one it creates).
pub fn mkdest(p: &Path) {
    fs::create_dir(p).unwrap();
    fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
}

pub fn no_locks(mut s: Snap) -> Snap {
    s.retain(|k, _| !k.ends_with(".jsonl.lock"));
    s
}

pub fn opts<'a>(from: &'a Path, to: &'a Path, execute: bool) -> Opts<'a> {
    Opts {
        sessions_dir: from,
        to,
        older_than_days: 30,
        execute,
        now: SystemTime::now(),
    }
}

pub fn go(from: &Path, to: &Path, execute: bool) -> Report {
    run(&opts(from, to, execute), &mut |_| Ok(())).unwrap()
}

pub fn out(r: &Report, id: &str) -> String {
    format!(
        "{:?}",
        r.rows
            .iter()
            .find(|x| x.id == id)
            .unwrap_or_else(|| panic!("{id} not listed: {r:?}"))
            .outcome
    )
}

pub fn crash_at(step: Step) -> impl FnMut(Step) -> io::Result<()> {
    move |s| {
        if s == step {
            Err(io::Error::other("crash"))
        } else {
            Ok(())
        }
    }
}
