//! Selection, dry run, the move, locks, states and names.

use super::support::*;
use crate::common::TestDir;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::time::{Duration, SystemTime};
use tole_cli::session::archive::{move_one, tmp_name, Outcome};
use tole_core::state::Pc;
use tole_core::storage::JsonlStorage;

#[test]
fn a_dry_run_lists_what_would_move_and_changes_nothing() {
    let t = TestDir::new("arch-dry");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "old-idle", 60);
    session(&from, "old-final", Pc::Final);
    age(&file(&from, "old-final"), 45);
    session(&from, "old-planning", Pc::Planning);
    age(&file(&from, "old-planning"), 50);
    fs::write(file(&from, "garbage"), b"not json\n").unwrap();
    age(&file(&from, "garbage"), 70);
    session(&from, "fresh", Pc::Idle);
    fs::write(from.join("notes.txt"), b"x").unwrap();
    for to_exists in [false, true] {
        if to_exists {
            fs::create_dir(&to).unwrap();
        }
        let before = (snap(&from), snap(&t));
        let r = go(&from, &to, false);
        assert_eq!(
            (snap(&from), snap(&t)),
            before,
            "dry run (archive exists: {to_exists})"
        );
        assert_eq!(out(&r, "old-idle"), "Would");
        assert_eq!(out(&r, "old-final"), "Would");
        assert!(out(&r, "old-planning").contains("not settled (state Planning)"));
        assert!(out(&r, "garbage").contains("does not replay"));
        assert_eq!((r.rows.len(), r.newer), (4, 1), "{r:?}");
        let text = r.render();
        assert!(text.contains("DRY RUN"), "{text}");
        assert!(text.contains("would move old-idle"), "{text}");
        assert!(text.contains("would move 2 "), "{text}");
        assert!(!to.join("old-idle.jsonl").exists());
    }
}

#[test]
fn a_move_is_byte_for_byte_with_the_mode_and_the_mtime_and_touches_nothing_else() {
    let t = TestDir::new("arch-move");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    old(&from, "b", 90);
    session(&from, "fresh", Pc::Idle);
    session(&from, "planning", Pc::Planning);
    age(&file(&from, "planning"), 60);
    for (n, b) in [
        ("notes.txt", "n"),
        ("x.jsonl.lock", "123"),
        ("x.jsonl.tmp", "t"),
        (".y.jsonl.archive-tmp", "p"),
    ] {
        fs::write(from.join(n), b).unwrap();
    }
    fs::set_permissions(file(&from, "a"), fs::Permissions::from_mode(0o640)).unwrap();
    fs::set_permissions(file(&from, "b"), fs::Permissions::from_mode(0o444)).unwrap();
    let (bytes_a, bytes_b) = (
        fs::read(file(&from, "a")).unwrap(),
        fs::read(file(&from, "b")).unwrap(),
    );
    let (m_a, m_b) = (
        fs::metadata(file(&from, "a")).unwrap().modified().unwrap(),
        fs::metadata(file(&from, "b")).unwrap().modified().unwrap(),
    );
    let kept = no_locks(snap(&from));
    let fake_lock = fs::metadata(from.join("x.jsonl.lock"))
        .unwrap()
        .modified()
        .unwrap();

    let r = go(&from, &to, true);
    assert_eq!(r.failed(), 0, "{}", r.render());
    assert!(
        matches!(
            r.rows.iter().find(|x| x.id == "a").unwrap().outcome,
            Outcome::Moved { warning: None }
        ),
        "{r:?}"
    );
    for (id, bytes, mtime, mode) in [("a", bytes_a, m_a, 0o640), ("b", bytes_b, m_b, 0o444)] {
        assert!(!file(&from, id).exists(), "{id}: the source is removed");
        let m = fs::metadata(file(&to, id)).unwrap();
        assert_eq!(fs::read(file(&to, id)).unwrap(), bytes, "{id}: same bytes");
        assert_eq!(m.modified().unwrap(), mtime, "{id}: same mtime");
        assert_eq!(m.permissions().mode() & 0o7777, mode, "{id}: same mode");
        // The archive is a sessions directory: the log replays as it did.
        assert!(JsonlStorage::open_read_only(file(&to, id)).is_ok());
    }
    assert_eq!(
        fs::metadata(&to).unwrap().permissions().mode() & 0o777,
        0o700,
        "created owner-only"
    );
    // The listing of the archive holds the moved files and no temp name.
    let mut names: Vec<_> = fs::read_dir(&to)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["a.jsonl", "b.jsonl"]);
    // Everything else is as it was: the new and the unsettled session, the
    // sidecars and the files that are not sessions (the sidecars of a and b
    // may have been created by the lock).
    let mut expect = kept;
    expect.retain(|k, _| !matches!(k.as_str(), "a.jsonl" | "b.jsonl"));
    expect.insert("x.jsonl.lock".into(), snap(&from)["x.jsonl.lock"].clone());
    let mut left = no_locks(snap(&from));
    left.insert("x.jsonl.lock".into(), snap(&from)["x.jsonl.lock"].clone());
    assert_eq!(left, expect);
    assert_eq!(fs::read(from.join("x.jsonl.lock")).unwrap(), b"123");
    assert_eq!(
        fs::metadata(from.join("x.jsonl.lock"))
            .unwrap()
            .modified()
            .unwrap(),
        fake_lock
    );
    // An existing archive directory keeps its own mode.
    let t2 = TestDir::new("arch-move2");
    let (from2, to2) = (t2.join("s"), t2.join("a"));
    old(&from2, "c", 40);
    fs::create_dir(&to2).unwrap();
    fs::set_permissions(&to2, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(go(&from2, &to2, true).failed(), 0);
    assert_eq!(
        fs::metadata(&to2).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[test]
fn a_locked_session_is_skipped_and_said_so_and_moves_once_free() {
    let t = TestDir::new("arch-lock");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "busy", 60);
    old(&from, "free", 60);
    let before = fs::read(file(&from, "busy")).unwrap();
    let held = JsonlStorage::open(file(&from, "busy")).unwrap();
    let r = go(&from, &to, true);
    assert!(
        out(&r, "busy").contains("locked: session is open for writing"),
        "{r:?}"
    );
    assert_eq!(out(&r, "free"), "Moved { warning: None }");
    assert_eq!(r.failed(), 0, "a lock is a skip, not a failure");
    assert_eq!(fs::read(file(&from, "busy")).unwrap(), before);
    assert!(!file(&to, "busy").exists());
    drop(held);
    let r = go(&from, &to, true);
    assert_eq!(out(&r, "busy"), "Moved { warning: None }");
}

#[test]
fn a_session_that_is_not_settled_or_does_not_replay_is_not_moved() {
    let t = TestDir::new("arch-state");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    session(&from, "planning", Pc::Planning);
    age(&file(&from, "planning"), 60);
    fs::write(file(&from, "garbage"), b"{\"v\":1,\"kind\":\"header\"\n").unwrap();
    age(&file(&from, "garbage"), 60);
    fs::write(file(&from, "empty"), b"").unwrap();
    age(&file(&from, "empty"), 60);
    let before = no_locks(snap(&from));
    let r = go(&from, &to, true);
    assert!(out(&r, "planning").contains("not settled"), "{r:?}");
    assert!(out(&r, "garbage").contains("does not replay"), "{r:?}");
    assert!(out(&r, "empty").contains("does not replay"), "{r:?}");
    assert_eq!(r.failed(), 0);
    assert_eq!(
        no_locks(snap(&from)),
        before,
        "not a byte of them changed (not even a torn-tail repair)"
    );
    assert!(
        !to.exists(),
        "nothing moved, so no archive directory was made"
    );
}

#[test]
fn what_is_under_the_cutoff_in_the_lock_is_rechecked() {
    let t = TestDir::new("arch-recheck");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    fs::create_dir(&to).unwrap();
    session(&from, "fresh", Pc::Idle);
    session(&from, "plan", Pc::Planning);
    age(&file(&from, "plan"), 60);
    let cutoff = SystemTime::now() - Duration::from_secs(30 * DAY);
    let mut no = |_| Ok(());
    for (id, why) in [("fresh", "written since"), ("plan", "not settled")] {
        let o = move_one(&file(&from, id), id, cutoff, &to, &mut no);
        assert!(
            matches!(&o, Outcome::Skipped(s) if s.contains(why)),
            "{id}: {o:?}"
        );
        assert!(file(&from, id).exists());
    }
    // A symbolic link named like a session is never followed or moved.
    let target = t.join("elsewhere.jsonl");
    fs::copy(file(&from, "plan"), &target).unwrap();
    symlink(&target, file(&from, "link")).unwrap();
    let o = move_one(&file(&from, "link"), "link", cutoff, &to, &mut no);
    assert!(matches!(o, Outcome::Skipped(_)), "{o:?}");
    let r = go(&from, &to, true);
    assert!(out(&r, "link").contains("not a regular file"), "{r:?}");
    assert!(fs::symlink_metadata(file(&from, "link"))
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(target.exists());
}

#[test]
fn a_taken_name_is_never_overwritten_and_a_stale_temp_is_refused() {
    let t = TestDir::new("arch-clobber");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    old(&from, "b", 60);
    old(&from, "c", 60);
    fs::create_dir(&to).unwrap();
    fs::write(file(&to, "a"), b"someone else's file").unwrap();
    // A partial copy of an interrupted run: tole did not make it in this run.
    fs::write(to.join(tmp_name("b")), b"half").unwrap();
    let before = (no_locks(snap(&from)), snap(&to));
    for execute in [false, true] {
        let r = go(&from, &to, execute);
        assert!(
            out(&r, "a").contains("already exists in the destination; it is not overwritten"),
            "{r:?}"
        );
        assert!(out(&r, "b").contains("partial copy"), "{r:?}");
        assert_eq!(r.failed(), 2, "{}", r.render());
    }
    let mut now = (no_locks(snap(&from)), snap(&to));
    now.0.remove("c.jsonl");
    now.1.remove("c.jsonl");
    let mut want = before;
    want.0.remove("c.jsonl");
    assert_eq!(now, want, "a and b are untouched on both sides");
    assert!(
        !file(&from, "c").exists() && file(&to, "c").exists(),
        "the other session still moved"
    );
}
