//! The destination checks, interrupted and corrupted moves, forks.

use super::support::*;
use crate::common::TestDir;
use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use tole_cli::session::archive::{run, tmp_name, Step};
use tole_core::state::Pc;
use tole_core::storage::JsonlStorage;

#[test]
fn the_destination_cannot_be_inside_the_sessions_directory_or_a_link() {
    let t = TestDir::new("arch-dest");
    let (from, outside) = (t.join("sessions"), t.join("outside"));
    old(&from, "a", 60);
    fs::create_dir_all(from.join("sub")).unwrap();
    fs::create_dir(&outside).unwrap();
    symlink(&from, outside.join("into")).unwrap(); // a parent that leads into the store
    symlink(&from, t.join("link-to-sessions")).unwrap();
    symlink(&outside, t.join("link-to-outside")).unwrap();
    let relative = from.join("sub/../");
    let cases: Vec<(PathBuf, &str)> = vec![
        (from.clone(), "inside"),
        (from.join("sub"), "inside"),
        (from.join("new"), "inside"),
        (relative, "inside"),
        (outside.join("into"), "symbolic link"),
        (outside.join("into/new"), "inside"),
        (t.join("link-to-sessions"), "symbolic link"),
        (t.join("link-to-outside"), "symbolic link"),
        (from.join("a.jsonl"), "not a directory"),
        (t.join("no/such/parent"), "must exist"),
    ];
    let before = snap(&t);
    for (to, want) in cases {
        for execute in [false, true] {
            let e = run(&opts(&from, &to, execute), &mut |_| Ok(())).unwrap_err();
            assert!(e.contains(want), "{}: {e}", to.display());
        }
    }
    assert_eq!(snap(&t), before, "nothing was created or moved");
}

#[test]
fn a_crash_at_any_step_leaves_the_whole_source_or_the_whole_verified_copy() {
    // `after_crash`: (the source is whole, the final copy is whole, a temp is left)
    let cases = [
        (Step::Copy, (true, false, false)),
        (Step::Verify, (true, false, true)),
        (Step::Publish, (true, false, true)),
        (Step::Linked, (true, true, true)),
        (Step::SyncDestination, (true, true, false)),
        (Step::SyncCopy, (true, true, false)),
        (Step::RemoveSource, (true, true, false)),
        (Step::SyncSource, (false, true, false)),
    ];
    for (step, (source, copy, temp)) in cases {
        let t = TestDir::new("arch-crash");
        let (from, to) = (t.join("sessions"), t.join("archive"));
        old(&from, "a", 60);
        let bytes = fs::read(file(&from, "a")).unwrap();
        let r = run(&opts(&from, &to, true), &mut crash_at(step)).unwrap();
        assert_eq!(out(&r, "a"), r#"Failed("interrupted")"#, "{step:?}");
        let state = (
            fs::read(file(&from, "a")).ok().map(|b| b == bytes),
            fs::read(file(&to, "a")).ok().map(|b| b == bytes),
            to.join(tmp_name("a")).exists(),
        );
        assert_eq!(
            state,
            (source.then_some(true), copy.then_some(true), temp),
            "{step:?}"
        );
        assert!(source || copy, "never neither: {step:?}");
        // A re-run: an identical copy in place finishes the move, a partial temp is
        // refused without losing the source, and a clean re-run (the owner removing
        // the stale temp) completes.
        let again = run(&opts(&from, &to, true), &mut |_| Ok(())).unwrap();
        match step {
            Step::SyncSource => assert!(again.rows.is_empty()),
            Step::Copy => assert_eq!(out(&again, "a"), "Moved { warning: None }"),
            // The copy is in place and identical: the rerun finishes the move.
            Step::Linked | Step::SyncDestination | Step::SyncCopy | Step::RemoveSource => {
                assert!(
                    out(&again, "a").contains("finished a previous move"),
                    "{again:?}"
                );
                assert!(!file(&from, "a").exists());
                assert_eq!(fs::read(file(&to, "a")).unwrap(), bytes);
                assert!(
                    !to.join(tmp_name("a")).exists(),
                    "{step:?}: the link-temp is removed"
                );
            }
            _ => {
                assert_eq!(again.failed(), 1, "{step:?}: {}", again.render());
                assert_eq!(fs::read(file(&from, "a")).unwrap(), bytes);
            }
        }
        if temp && step != Step::Linked {
            fs::remove_file(to.join(tmp_name("a"))).unwrap();
            let r = go(&from, &to, true);
            assert_eq!(out(&r, "a"), "Moved { warning: None }");
            assert_eq!(fs::read(file(&to, "a")).unwrap(), bytes);
        }
    }
}

#[test]
fn a_copy_that_differs_or_a_source_that_changed_is_never_followed_by_a_removal() {
    let flip = |to: &Path| {
        let p = to.join(tmp_name("a"));
        let mut b = fs::read(&p).unwrap();
        b[10] ^= 1;
        fs::write(&p, b).unwrap();
    };
    let cut = |to: &Path| {
        File::options()
            .write(true)
            .open(to.join(tmp_name("a")))
            .unwrap()
            .set_len(5)
            .unwrap()
    };
    let grow = |from: &Path| {
        use std::io::Write;
        File::options()
            .append(true)
            .open(file(from, "a"))
            .unwrap()
            .write_all(b"{}\n")
            .unwrap();
    };
    type Corrupt<'a> = &'a dyn Fn(&Path, &Path);
    let cases: [(Step, Corrupt, &str); 4] = [
        (Step::Verify, &|_, to| flip(to), "differs"),
        (Step::Verify, &|_, to| cut(to), "bytes"),
        (Step::Verify, &|from, _| grow(from), "changed"),
        (
            Step::SyncDestination,
            &|from, _| grow(from),
            "source changed after the copy",
        ),
    ];
    for (at, corrupt, msg) in cases {
        let t = TestDir::new("arch-corrupt");
        let (from, to) = (t.join("sessions"), t.join("archive"));
        old(&from, "a", 60);
        let first = fs::read(file(&from, "a")).unwrap();
        let mut hook = |s| {
            if s == at {
                corrupt(&from, &to);
            }
            Ok(())
        };
        let r = run(&opts(&from, &to, true), &mut hook).unwrap();
        let o = out(&r, "a");
        assert!(o.starts_with("Failed") && o.contains(msg), "{msg}: {o}");
        assert!(file(&from, "a").exists(), "the source is kept: {msg}");
        assert!(fs::read(file(&from, "a")).unwrap().starts_with(&first));
        assert!(
            !to.join(tmp_name("a")).exists(),
            "an own temp is cleaned up: {msg}"
        );
        // Before the copy was linked in, no file with the final name exists; after, it is
        // the whole verified copy of the bytes the lock saw.
        match fs::read(file(&to, "a")) {
            Ok(b) => assert_eq!(b, first, "{msg}"),
            Err(_) => assert!(at == Step::Verify, "{msg}"),
        }
    }
}

#[test]
fn a_fork_is_moved_alone_and_its_parent_stays_readable() {
    let t = TestDir::new("arch-fork");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    session(&from, "parent", Pc::Final);
    drop(JsonlStorage::fork(file(&from, "parent"), &from, "child", None).unwrap());
    for id in ["parent", "child"] {
        age(&file(&from, id), 60);
    }
    // Only the parent is old enough: it moves, the fork is a root of the tree.
    age(&file(&from, "child"), 1);
    assert_eq!(go(&from, &to, true).failed(), 0);
    assert!(file(&to, "parent").exists() && file(&from, "child").exists());
    let lines = tole_cli::session::index::tree_lines(tole_cli::session::index::tree_nodes(&from));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("child"),
        "a fork whose source moved is a root: {lines:?}"
    );
    assert!(
        JsonlStorage::open(file(&from, "child")).is_ok(),
        "the fork resumes on its own"
    );
    // Both old: both move, each alone, no ordering needed.
    age(&file(&from, "child"), 60);
    let r = go(&from, &to, true);
    assert_eq!(out(&r, "child"), "Moved { warning: None }");
    assert!(JsonlStorage::open(file(&to, "child")).is_ok());
}

#[test]
fn a_name_taken_after_the_checks_is_not_replaced() {
    // Someone creates the destination name between the judge and the link.
    let t = TestDir::new("arch-race");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    old(&from, "a", 60);
    let bytes = fs::read(file(&from, "a")).unwrap();
    let mut hook = |s| {
        if s == Step::Publish {
            fs::write(file(&to, "a"), b"theirs").unwrap();
        }
        Ok(())
    };
    let r = run(&opts(&from, &to, true), &mut hook).unwrap();
    assert!(out(&r, "a").contains("already exists"), "{r:?}");
    assert_eq!(fs::read(file(&to, "a")).unwrap(), b"theirs");
    assert_eq!(fs::read(file(&from, "a")).unwrap(), bytes);
    assert!(!to.join(tmp_name("a")).exists());
}
