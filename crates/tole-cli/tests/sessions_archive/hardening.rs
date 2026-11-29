//! Hardening found by review: lock errors, the final name, hard links, the
//! destination mode, a finished rerun, the link fallback.

use super::support::*;
use crate::common::TestDir;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};
use tole_cli::session::archive::{move_one, run, tmp_name, Outcome, Step};
use tole_core::state::Pc;

#[test]
fn a_lock_that_cannot_be_taken_is_a_failure_not_a_skip() {
    let t = TestDir::new("arch-lockerr");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "f1", 60);
    old(&from, "f2", 60);
    // A directory where the sidecar belongs: the lock cannot be taken (not EWOULDBLOCK).
    fs::remove_file(from.join("f1.jsonl.lock")).unwrap();
    fs::create_dir(from.join("f1.jsonl.lock")).unwrap();
    let before = no_locks(snap(&from));
    let r = go(&from, &to, true);
    assert!(
        out(&r, "f1").starts_with("Failed(\"cannot take the writer lock"),
        "{r:?}"
    );
    assert_eq!(out(&r, "f2"), "Moved { warning: None }");
    assert_eq!(r.failed(), 1);
    assert!(file(&from, "f1").exists());
    assert!(r.render().contains("FAILED"), "{}", r.render());
    let mut after = snap(&from);
    after.retain(|k, _| !k.starts_with("f2"));
    assert_eq!(after.get("f1.jsonl"), before.get("f1.jsonl"));
}

#[test]
fn the_final_name_must_be_the_verified_file_before_the_source_goes() {
    // The final name is replaced by another file of the same length (a link
    // that lies, or a name swapped since): the source is kept.
    let t = TestDir::new("arch-final");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    let bytes = fs::read(file(&from, "a")).unwrap();
    let mut hook = |s| {
        if s == Step::SyncDestination {
            // Another file first, then renamed over the name: a freed inode
            // number could otherwise be reused and look like the same file.
            fs::write(to.join("other"), &bytes).unwrap();
            fs::rename(to.join("other"), file(&to, "a")).unwrap();
        }
        Ok(())
    };
    let r = run(&opts(&from, &to, true), &mut hook).unwrap();
    assert!(out(&r, "a").contains("is not the verified copy"), "{r:?}");
    assert_eq!(
        fs::read(file(&from, "a")).unwrap(),
        bytes,
        "the source is kept"
    );
    // A final name that is shorter is refused the same way.
    let t = TestDir::new("arch-final2");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    let mut hook = |s| {
        if s == Step::SyncDestination {
            fs::write(file(&to, "a"), b"short").unwrap();
        }
        Ok(())
    };
    let r = run(&opts(&from, &to, true), &mut hook).unwrap();
    assert!(out(&r, "a").contains("is not the verified copy"), "{r:?}");
    assert!(file(&from, "a").exists());
}

#[test]
fn a_rerun_finishes_a_move_only_for_an_identical_copy_of_a_settled_unchanged_source() {
    let t = TestDir::new("arch-finish");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "same", 60);
    old(&from, "other", 60);
    old(&from, "plan", 60);
    session(&from, "plan2", Pc::Planning);
    age(&file(&from, "plan2"), 60);
    mkdest(&to);
    for id in ["same", "plan2"] {
        fs::copy(file(&from, id), file(&to, id)).unwrap();
    }
    let mut longer = fs::read(file(&from, "other")).unwrap();
    longer.push(b'\n');
    fs::write(file(&to, "other"), longer).unwrap();
    let before = snap(&to);
    // The dry run says what it would do and changes nothing.
    let r = go(&from, &to, false);
    assert_eq!(out(&r, "same"), "WouldFinish");
    assert!(
        out(&r, "other").contains("differs from the source"),
        "{r:?}"
    );
    assert!(r.render().contains("would finish"), "{}", r.render());
    assert_eq!(snap(&to), before);
    let r = go(&from, &to, true);
    assert!(
        out(&r, "same").contains("finished a previous move"),
        "{r:?}"
    );
    assert!(
        !file(&from, "same").exists(),
        "the source of an identical copy is removed"
    );
    // A different copy, and an unsettled source, are never finished.
    assert!(
        out(&r, "other").contains("differs from the source"),
        "{r:?}"
    );
    assert!(file(&from, "other").exists());
    assert!(out(&r, "plan2").contains("not settled"), "{r:?}");
    assert!(file(&from, "plan2").exists());
    assert_eq!(r.failed(), 1);
}

#[test]
fn a_file_with_more_than_one_name_is_not_moved() {
    let t = TestDir::new("arch-nlink");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    fs::hard_link(file(&from, "a"), from.join("backup-of-a.jsonl.bak")).unwrap();
    let before = no_locks(snap(&from));
    for execute in [false, true] {
        let r = go(&from, &to, execute);
        assert!(out(&r, "a").contains("more than one hard link"), "{r:?}");
        assert_eq!(r.failed(), 0);
    }
    // And under the lock, if the name was added after the listing.
    let cutoff = SystemTime::now() - Duration::from_secs(30 * DAY);
    mkdest(&to);
    let o = move_one(&file(&from, "a"), "a", cutoff, &to, &mut |_| Ok(()));
    assert!(
        matches!(&o, Outcome::Skipped(s) if s.contains("hard link")),
        "{o:?}"
    );
    assert_eq!(no_locks(snap(&from)), before);
    assert!(fs::read_dir(&to).unwrap().next().is_none());
}

#[test]
fn an_archive_directory_open_to_group_or_others_is_refused() {
    let t = TestDir::new("arch-mode");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    fs::create_dir(&to).unwrap();
    for mode in [0o755, 0o750, 0o707] {
        fs::set_permissions(&to, fs::Permissions::from_mode(mode)).unwrap();
        let before = (snap(&from), snap(&to));
        for execute in [false, true] {
            let e = run(&opts(&from, &to, execute), &mut |_| Ok(())).unwrap_err();
            assert!(
                e.contains("open to group or others") && e.contains("chmod 700"),
                "{mode:o}: {e}"
            );
        }
        assert_eq!((snap(&from), snap(&to)), before, "{mode:o}");
    }
    fs::set_permissions(&to, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(go(&from, &to, true).failed(), 0);
    // A directory the command makes itself is owner-only whatever the umask says.
    let t = TestDir::new("arch-mode2");
    let (from, to) = (t.join("s"), t.join("a"));
    old(&from, "b", 60);
    assert_eq!(go(&from, &to, true).failed(), 0);
    assert_eq!(
        fs::metadata(&to).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn publish_falls_back_to_a_rename_only_when_the_file_system_has_no_hard_links() {
    use std::io::{Error, ErrorKind};
    use tole_core::storage::archive_fs::publish_with;
    let t = TestDir::new("arch-publish");
    let attempt = |link_error: Option<Error>, dst_exists: bool| {
        let (tmp, dst) = (t.join("tmp"), t.join("final"));
        let _ = fs::remove_file(&dst);
        fs::write(&tmp, b"copy").unwrap();
        if dst_exists {
            fs::write(&dst, b"theirs").unwrap();
        }
        let link = |a: &Path, b: &Path| match &link_error {
            Some(e) => Err(Error::from(e.kind())),
            None => fs::hard_link(a, b),
        };
        let r = publish_with(&link, &tmp, &dst);
        let (has_tmp, content) = (tmp.exists(), fs::read(&dst).ok());
        let _ = fs::remove_file(&tmp);
        (r, has_tmp, content)
    };
    // "No hard links here": EPERM, ENOTSUP-like, EXDEV-like fall back to the rename.
    for kind in [
        ErrorKind::PermissionDenied,
        ErrorKind::Unsupported,
        ErrorKind::CrossesDevices,
    ] {
        let (r, has_tmp, content) = attempt(Some(Error::from(kind)), false);
        assert_eq!(r, Ok(false), "{kind:?}");
        assert!(!has_tmp, "{kind:?}: the temp was renamed");
        assert_eq!(content.as_deref(), Some(&b"copy"[..]));
    }
    // ... but not over a name that is taken.
    let (r, has_tmp, content) = attempt(Some(Error::from(ErrorKind::Unsupported)), true);
    assert!(r.unwrap_err().contains("already exists"));
    assert!(has_tmp);
    assert_eq!(content.as_deref(), Some(&b"theirs"[..]));
    // Any other error does NOT fall back: ENOSPC, EIO, EMLINK, a taken name.
    for e in [
        Error::from_raw_os_error(28),
        Error::from_raw_os_error(5),
        Error::from_raw_os_error(31),
        Error::from(ErrorKind::AlreadyExists),
    ] {
        let shown = e.to_string();
        let (r, has_tmp, content) = attempt(Some(e), false);
        assert!(r.is_err(), "{shown}");
        assert!(has_tmp && content.is_none(), "{shown}: no rename happened");
    }
    // And the link itself works when nothing is wrong.
    let (r, has_tmp, content) = attempt(None, false);
    assert_eq!(r, Ok(false));
    assert!(!has_tmp && content.as_deref() == Some(&b"copy"[..]));
}

#[test]
fn a_finish_never_trusts_a_name_that_changed_after_the_compare() {
    // The copy of an interrupted move is in place. At the hook (after the finish
    // was decided) the final name is overwritten in place with same-length
    // garbage, or replaced by another file: the source must be kept.
    type Swap = fn(&Path, &[u8]);
    let garbage: Swap = |p, b| fs::write(p, vec![b'X'; b.len()]).unwrap();
    let same_bytes_new_inode: Swap = |p, b| {
        fs::remove_file(p).unwrap();
        fs::write(p, b).unwrap();
    };
    let cases = [
        (
            "garbage in place, before the open",
            Step::SyncDestination,
            garbage,
        ),
        (
            "garbage in place, after the compare point",
            Step::SyncCopy,
            garbage,
        ),
        (
            "another file, after the open",
            Step::SyncCopy,
            same_bytes_new_inode,
        ),
    ];
    for (name, at, swap) in cases {
        let t = TestDir::new("arch-finish-swap");
        let (from, to) = (t.join("sessions"), t.join("archive"));
        old(&from, "a", 60);
        mkdest(&to);
        fs::copy(file(&from, "a"), file(&to, "a")).unwrap();
        let bytes = fs::read(file(&from, "a")).unwrap();
        let mut hook = |s| {
            if s == at {
                swap(&file(&to, "a"), &bytes);
            }
            Ok(())
        };
        let r = run(&opts(&from, &to, true), &mut hook).unwrap();
        assert!(
            out(&r, "a").contains("is not the verified copy"),
            "{name}: {r:?}"
        );
        assert_eq!(
            fs::read(file(&from, "a")).unwrap(),
            bytes,
            "{name}: the source is kept"
        );
    }
}

#[test]
fn a_finish_syncs_the_final_file_before_it_removes_the_source() {
    let t = TestDir::new("arch-finish-sync");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    mkdest(&to);
    fs::copy(file(&from, "a"), file(&to, "a")).unwrap();
    let mut seen = Vec::new();
    let mut hook = |s| {
        seen.push(s);
        Ok(())
    };
    let r = run(&opts(&from, &to, true), &mut hook).unwrap();
    assert!(out(&r, "a").contains("this run fsynced it"), "{r:?}");
    let at = |s| seen.iter().position(|x| *x == s).unwrap();
    assert!(at(Step::SyncCopy) < at(Step::RemoveSource), "{seen:?}");
    assert!(at(Step::SyncDestination) < at(Step::SyncCopy), "{seen:?}");
    assert!(
        !seen.contains(&Step::Copy),
        "a finish copies nothing: {seen:?}"
    );
    // The dry run says the same before it happens.
    let t = TestDir::new("arch-finish-dry");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    mkdest(&to);
    fs::copy(file(&from, "a"), file(&to, "a")).unwrap();
    let text = go(&from, &to, false).render();
    assert!(
        text.contains("you copied it") && text.contains("fsyncs it, then removes the source"),
        "{text}"
    );
}

#[test]
fn a_leftover_temp_that_is_a_link_of_the_final_file_is_finished_any_other_is_refused() {
    let t = TestDir::new("arch-linktmp");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "linked", 60);
    old(&from, "stale", 60);
    mkdest(&to);
    let tmp = |id: &str| to.join(tmp_name(id));
    for id in ["linked", "stale"] {
        fs::copy(file(&from, id), file(&to, id)).unwrap();
    }
    fs::hard_link(file(&to, "linked"), tmp("linked")).unwrap();
    fs::write(tmp("stale"), b"half").unwrap(); // another file: a partial copy
    let r = go(&from, &to, true);
    assert!(
        out(&r, "linked").contains("finished a previous move"),
        "{r:?}"
    );
    assert!(!file(&from, "linked").exists() && !tmp("linked").exists());
    assert!(out(&r, "stale").contains("partial copy"), "{r:?}");
    assert!(file(&from, "stale").exists() && tmp("stale").exists());
}

#[test]
fn a_new_archive_directory_needs_a_parent_others_cannot_rename_in() {
    let t = TestDir::new("arch-parent");
    let (from, parent) = (t.join("sessions"), t.join("parent"));
    old(&from, "a", 60);
    fs::create_dir(&parent).unwrap();
    let to = parent.join("archive");
    for (mode, ok) in [
        (0o777, false),
        (0o770, false),
        (0o757, false),
        (0o1777, true),
        (0o755, true),
    ] {
        fs::set_permissions(&parent, fs::Permissions::from_mode(mode)).unwrap();
        let r = run(&opts(&from, &to, false), &mut |_| Ok(()));
        match (ok, r) {
            (true, Ok(_)) => {}
            (false, Err(e)) => assert!(e.contains("sticky bit"), "{mode:o}: {e}"),
            (_, r) => panic!("{mode:o}: {r:?}"),
        }
        assert!(!to.exists());
    }
    // An existing destination is judged by its own mode, not its parent's.
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o777)).unwrap();
    mkdest(&to);
    assert_eq!(go(&from, &to, true).failed(), 0);
}

#[test]
fn the_normal_path_also_compares_through_the_handle_before_the_unlink() {
    // An in-place overwrite of the final file after the verify keeps the source.
    let t = TestDir::new("arch-normal-last");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    let bytes = fs::read(file(&from, "a")).unwrap();
    let mut hook = |s| {
        if s == Step::SyncCopy {
            fs::write(file(&to, "a"), vec![b'X'; bytes.len()]).unwrap();
        }
        Ok(())
    };
    let r = run(&opts(&from, &to, true), &mut hook).unwrap();
    assert!(out(&r, "a").contains("is not the verified copy"), "{r:?}");
    assert_eq!(fs::read(file(&from, "a")).unwrap(), bytes);
}
