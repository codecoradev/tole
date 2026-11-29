//! The real `tole` binary: the CLI shape, the owner-only guard (#684) for the
//! dry run and the move, a locked session, the exit status, and the archive
//! read as a sessions directory.

use super::support::*;
use crate::common::{self, TestDir};
use std::fs;
use std::path::Path;
use std::process::{Output, Stdio};
use tole_core::state::Pc;
use tole_core::storage::JsonlStorage;

fn tole(home: &Path, extra: &[(&str, &str)], args: &[&str]) -> Output {
    // Run in the test's own directory: no ancestor `.tole/config.toml` of the checkout.
    let work = home.parent().unwrap_or(home);
    let mut cmd = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), home, extra);
    cmd.args(args)
        .current_dir(work)
        .env("TOLE_NO_UPDATE_CHECK", "1")
        .env("TOLE_NO_SESSION_INDEX", "1")
        .env_remove("TOLE_UNDER_SESSION")
        .env_remove("TOLE_AGENT_DEPTH")
        .env_remove("TOLE_BASE_URL")
        .env_remove("TOLE_API_KEY")
        .stdin(Stdio::null());
    for (k, v) in extra {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn archive<'a>(from: &'a Path, to: &'a Path, execute: bool) -> Vec<&'a str> {
    let mut a = vec![
        "-s",
        from.to_str().unwrap(),
        "sessions",
        "archive",
        "--to",
        to.to_str().unwrap(),
        "--older-than",
        "30",
    ];
    if execute {
        a.push("--execute");
    }
    a
}

#[test]
fn the_cli_dry_runs_then_moves_and_the_archive_is_a_sessions_directory() {
    let t = TestDir::new("arch-e2e");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    let h = TestDir::new("arch-home");
    let home = h.join("h");
    old(&from, "s-old", 60);
    session(&from, "s-new", Pc::Idle);
    let before = (snap(&from), snap(&t));
    let o = tole(&home, &[], &archive(&from, &to, false));
    assert!(o.status.success(), "{}", text(&o));
    assert!(
        text(&o).contains("DRY RUN") && text(&o).contains("would move s-old"),
        "{}",
        text(&o)
    );
    assert_eq!((snap(&from), snap(&t)), before, "a dry run changes nothing");

    let o = tole(&home, &[], &archive(&from, &to, true));
    assert!(o.status.success(), "{}", text(&o));
    assert!(
        text(&o).contains("moved      s-old") && text(&o).contains("(verified)"),
        "{}",
        text(&o)
    );
    let list = tole(&home, &[], &["-s", from.to_str().unwrap(), "sessions"]);
    assert!(
        text(&list).contains("s-new") && !text(&list).contains("s-old"),
        "{}",
        text(&list)
    );

    // `resume` of an archived id says there is no such session; the archive is
    // read by pointing --sessions-dir at it.
    let o = tole(
        &home,
        &[],
        &["-s", from.to_str().unwrap(), "resume", "s-old"],
    );
    assert!(
        !o.status.success() && text(&o).contains("no session with id or name"),
        "{}",
        text(&o)
    );
    let list = tole(&home, &[], &["-s", to.to_str().unwrap(), "sessions"]);
    assert!(text(&list).contains("s-old"), "{}", text(&list));
    let st = tole(&home, &[], &["-s", to.to_str().unwrap(), "status", "s-old"]);
    assert!(
        st.status.success() && text(&st).contains("session: s-old"),
        "{}",
        text(&st)
    );
}

#[test]
fn it_is_an_owner_command_refused_under_a_session_even_as_a_dry_run() {
    for marker in [("TOLE_UNDER_SESSION", "1"), ("TOLE_AGENT_DEPTH", "1")] {
        for execute in [false, true] {
            let t = TestDir::new("arch-owner");
            let (from, to) = (t.join("sessions"), t.join("archive"));
            let h = TestDir::new("arch-home");
            let home = h.join("h");
            old(&from, "s-old", 60);
            let before = snap(&t);
            let o = tole(&home, &[marker], &archive(&from, &to, execute));
            assert!(
                !o.status.success() && text(&o).contains("#684"),
                "{}",
                text(&o)
            );
            assert_eq!(snap(&t), before, "nothing was touched or created");
        }
    }
}

#[test]
fn a_locked_session_is_skipped_by_the_binary_and_a_failure_is_a_failing_exit() {
    let t = TestDir::new("arch-e2e-lock");
    let (from, to) = (t.join("sessions"), t.join("archive"));
    let h = TestDir::new("arch-home");
    let home = h.join("h");
    old(&from, "s-busy", 60);
    old(&from, "s-taken", 60);
    mkdest(&to);
    fs::write(to.join("s-taken.jsonl"), b"x").unwrap();
    let held = JsonlStorage::open(file(&from, "s-busy")).unwrap();
    let o = tole(&home, &[], &archive(&from, &to, true));
    assert!(
        text(&o).contains("skip       s-busy")
            && text(&o).contains("locked: session is open for writing by pid"),
        "{}",
        text(&o)
    );
    assert!(
        !o.status.success() && text(&o).contains("FAILED"),
        "a taken name fails the run: {}",
        text(&o)
    );
    assert!(file(&from, "s-busy").exists() && file(&from, "s-taken").exists());
    drop(held);
}

#[test]
fn the_flags_are_checked() {
    let t = TestDir::new("arch-e2e-flags");
    let h = TestDir::new("arch-home");
    let home = h.join("h");
    let d = t.join("s");
    fs::create_dir(&d).unwrap();
    let sd = d.to_str().unwrap();
    // Each case fails in clap (exit 2) with its own message, so removing the
    // `range(1..)` or the conflict between `--tree` and `archive` is noticed.
    let cases: [(&[&str], &str); 4] = [
        (&["sessions", "archive", "--older-than", "30"], "--to <DIR>"),
        (&["sessions", "archive", "--to", "x"], "--older-than <DAYS>"),
        (
            &["sessions", "archive", "--to", "x", "--older-than", "0"],
            "0 is not in 1..",
        ),
        (
            &[
                "sessions",
                "--tree",
                "archive",
                "--to",
                "x",
                "--older-than",
                "1",
            ],
            "cannot be used with",
        ),
    ];
    for (args, msg) in cases {
        let mut a = vec!["-s", sd];
        a.extend(args);
        let o = tole(&home, &[], &a);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", text(&o));
        assert!(text(&o).contains(msg), "{args:?}: {}", text(&o));
    }
    // The listing and its flags are as before.
    for args in [vec!["sessions"], vec!["sessions", "--tree"]] {
        let mut a = vec!["-s", sd];
        a.extend(args);
        assert!(tole(&home, &[], &a).status.success());
    }
}

#[test]
fn a_missing_sessions_directory_is_an_empty_store_but_a_bad_destination_is_still_reported() {
    let t = TestDir::new("arch-e2e-fresh");
    let h = TestDir::new("arch-home");
    let home = h.join("h");
    let (from, to) = (t.join("no-such"), t.join("archive"));
    for execute in [false, true] {
        let o = tole(&home, &[], &archive(&from, &to, execute));
        assert!(o.status.success(), "{}", text(&o));
        assert!(
            text(&o).contains("no sessions in") && text(&o).contains("does not exist"),
            "{}",
            text(&o)
        );
        assert!(!to.exists(), "nothing is created for an empty store");
    }
    // A destination that cannot be used is reported even then.
    let file = t.join("a-file");
    fs::write(&file, b"x").unwrap();
    for bad in [file, t.join("no/such/parent")] {
        let o = tole(&home, &[], &archive(&from, &bad, false));
        assert!(!o.status.success(), "{}", text(&o));
        assert!(
            text(&o).contains("not a directory") || text(&o).contains("must exist"),
            "{}",
            text(&o)
        );
    }
}
