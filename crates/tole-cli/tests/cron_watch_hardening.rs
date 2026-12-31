//! Change-watch jobs (#1392), review hardening: a watch must not trigger
//! itself, the baseline rule, what a check fingerprints (raw bytes, escaped
//! names, the output cap), unreadable directories and the snapshot file.
#![cfg(all(unix, feature = "shell-tools"))]

mod common;
use common::TestDir;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tole_cli::cron::watch::{Spec, WatchArgs};
use tole_cli::cron::{self, store, CreateSpec, EditSpec, RunRow, TickOptions};
use tole_core::discussion::sha256_hex;
use tole_core::ledger::{Job, RunStatus};

const T: i64 = 1_767_225_600;
const EVERY: i64 = 300;
const OPTS: TickOptions = TickOptions::standalone(2);

fn dirs(tag: &str) -> (TestDir, TestDir) {
    (
        TestDir::new(&format!("tole-watchhard-{tag}-cron")),
        TestDir::new(&format!("tole-watchhard-{tag}-work")),
    )
}

/// A script job `w` (body: `echo ran`) that watches `what`.
fn script_job(work: &Path, what: &str) -> CreateSpec {
    CreateSpec {
        id: Some("w".into()),
        schedule: "@every 5m".into(),
        script: Some("echo ran".into()),
        workdir: work.to_path_buf(),
        watch: Some(Spec::parse(what).unwrap()),
        ..CreateSpec::default()
    }
}

fn watched(cron: &Path, work: &Path, what: &str) {
    cron::create(cron, script_job(work, what), T).unwrap();
}

/// The `n`th check after the job was saved at `T`.
fn tick(cron: &Path, n: i64) -> RunRow {
    let before = cron::runs(cron, None).unwrap().len();
    cron::tick(cron, T + n * EVERY, &OPTS).unwrap();
    cron::runs(cron, None).unwrap().split_off(before).remove(0)
}

fn w(r: &RunRow) -> &Value {
    &r.usage.as_ref().unwrap()["watch"]
}

fn body_ran(cron: &Path, r: &RunRow) -> bool {
    std::fs::read_to_string(cron::tick::output_path(cron, &r.fire_id)).is_ok_and(|o| o == "ran\n")
}

fn refused(r: anyhow::Result<Job>) -> String {
    format!("{:#}", r.expect_err("must be refused"))
}

fn set_mtime(path: &Path, secs: u64) {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
    std::fs::File::open(path).unwrap().set_modified(t).unwrap();
}

#[test]
fn a_watch_of_the_workdir_does_not_see_the_session_dir_or_git() {
    let (cron, work) = dirs("self");
    std::fs::create_dir_all(work.join(".tole/sessions")).unwrap();
    std::fs::create_dir_all(work.join(".git")).unwrap();
    std::fs::write(work.join("a.txt"), "a").unwrap();
    watched(&cron, &work, "folder:.");
    assert_eq!(w(&tick(&cron, 1))["baseline"], true);
    // What an agent run writes (its session) and what git writes.
    std::fs::write(work.join(".tole/sessions/cron-1.jsonl"), "{}").unwrap();
    std::fs::write(work.join(".tole/new"), "x").unwrap();
    std::fs::write(work.join(".git/HEAD"), "ref").unwrap();
    let r = tick(&cron, 2);
    assert_eq!(w(&r)["changed"], false, "the run must not trigger itself");
    // A real change is still seen.
    std::fs::write(work.join("b.txt"), "b").unwrap();
    assert!(body_ran(&cron, &tick(&cron, 3)));
}

#[test]
fn a_job_whose_own_output_lands_in_what_it_watches_is_refused() {
    let (cron, work) = dirs("overlap");
    let with = |id: &str, what: &str, deliver: &[&str], notify: bool| {
        let mut s = script_job(&work, what);
        s.id = Some(id.into());
        s.deliver = deliver.iter().map(|d| (*d).to_string()).collect();
        s.watch.as_mut().unwrap().notify_on_no_change = notify;
        cron::create(&cron, s, T)
    };
    for (what, deliver, notify) in [
        ("folder:out", "file:out/log.txt", false),
        ("folder:out", "file:out/deep/er/log.txt", false),
        ("file:log.txt", "file:log.txt", false),
        ("file:./log.txt", "file:log.txt", true),
        ("folder:.", "file:log.txt", true),
    ] {
        let e = refused(with("o", what, &[deliver], notify));
        assert!(
            e.contains("--watch") && e.contains("trigger the next"),
            "{what} {deliver}: {e}"
        );
    }
    // Next to it, or in another folder, is fine, and so is a log delivery.
    assert!(with("a", "folder:in", &["file:out/log.txt"], true).is_ok());
    assert!(with("b", "file:in.txt", &["log", "file:in.txt.log"], false).is_ok());
    assert!(with("c", "folder:in", &["file:input/log.txt"], false).is_ok());
    // An edit that adds the delivery is held to the same rule.
    let edit = EditSpec {
        deliver: vec!["file:in/log.txt".into()],
        ..EditSpec::default()
    };
    let e = refused(cron::edit(&cron, "a", edit, T + 1));
    assert!(e.contains("trigger the next"), "{e}");
}

#[test]
fn an_agent_job_may_not_watch_the_dir_its_session_is_written_to() {
    let (cron, work) = dirs("agentdir");
    let agent = |what: &str| {
        let mut s = script_job(&work, what);
        s.id = Some("ag".into());
        s.script = None;
        s.prompt = Some("look".into());
        cron::create(&cron, s, T)
    };
    for what in [
        "folder:.tole",
        "folder:.tole/sessions",
        "file:.tole/x.jsonl",
    ] {
        let e = refused(agent(what));
        assert!(e.contains("under .tole"), "{what}: {e}");
    }
    assert!(agent("folder:.").is_ok(), "the walk skips .tole itself");
    // A script job writes no session there.
    watched(&cron, &work, "folder:.tole");
}

#[test]
fn editing_the_watch_of_a_job_an_agent_made_is_refused() {
    let (cron, work) = dirs("agentjob");
    let mut j: Job = serde_json::from_value(json!({
        "id": "hand", "schedule": "@every 5m", "at": T, "mode": "script", "script": "true",
        "workdir": work.display().to_string(), "timeout_secs": 30
    }))
    .unwrap();
    j.extra.insert("created_by".into(), "agent".into());
    store::with_lock(&cron, |l| Ok(l.put_job(j)?)).unwrap();
    let edit = |args: WatchArgs| EditSpec {
        watch: args,
        ..EditSpec::default()
    };
    let e = refused(cron::edit(
        &cron,
        "hand",
        edit(WatchArgs {
            watch: Some("file:f".into()),
            ..WatchArgs::default()
        }),
        T + 1,
    ));
    assert!(e.contains("only a job saved by its owner may watch"), "{e}");
    // Nothing was saved: the job is still the plain one.
    let l = store::open_read(&cron).unwrap();
    assert!(!l
        .state()
        .job("hand")
        .unwrap()
        .job
        .extra
        .contains_key("watch"));
}

#[test]
fn a_fire_claimed_in_the_second_of_an_edit_is_not_the_baseline() {
    let (cron, work) = dirs("sameat");
    std::fs::write(work.join("f"), "one").unwrap();
    watched(&cron, &work, "file:f");
    assert_eq!(w(&tick(&cron, 1))["baseline"], true);
    // The edit lands in the very second the fire above was claimed.
    std::fs::write(work.join("f"), "two").unwrap();
    let name = EditSpec {
        name: Some("n".into()),
        ..EditSpec::default()
    };
    cron::edit(&cron, "w", name, T + EVERY).unwrap();
    let r = tick(&cron, 2);
    assert_eq!(w(&r)["baseline"], true, "the edit re-baselines");
    assert!(!body_ran(&cron, &r));
}

#[test]
fn a_command_over_the_output_cap_is_a_failed_check() {
    let (cron, work) = dirs("cap");
    std::fs::write(work.join("big.txt"), vec![b'x'; (1 << 20) + 10]).unwrap();
    watched(&cron, &work, "command:cat big.txt");
    let r = tick(&cron, 1);
    assert_eq!(r.status, Some(RunStatus::Error));
    assert_eq!(w(&r)["check_failed"], true);
    let out = std::fs::read_to_string(cron::tick::output_path(&cron, &r.fire_id)).unwrap();
    assert!(out.contains("output over the 1 MiB cap"), "{out}");
    // Exactly at the cap is fine, and a change at its last byte is seen.
    std::fs::write(work.join("big.txt"), vec![b'x'; 1 << 20]).unwrap();
    assert_eq!(w(&tick(&cron, 2))["baseline"], true);
    let mut bytes = vec![b'x'; 1 << 20];
    *bytes.last_mut().unwrap() = b'y';
    std::fs::write(work.join("big.txt"), bytes).unwrap();
    assert!(body_ran(&cron, &tick(&cron, 3)));
}

#[test]
fn two_different_invalid_utf8_outputs_are_a_change() {
    let (cron, work) = dirs("raw");
    std::fs::write(work.join("o.bin"), b"a\xff").unwrap();
    watched(&cron, &work, "command:cat o.bin");
    tick(&cron, 1);
    std::fs::write(work.join("o.bin"), b"a\xfe").unwrap();
    assert!(
        body_ran(&cron, &tick(&cron, 2)),
        "both read as U+FFFD as text"
    );
}

/// Linux: a file name is bytes. macOS cannot make this fixture; its half is
/// `names_with_invalid_bytes_cannot_exist` below (#1414).
#[cfg(not(target_os = "macos"))]
#[test]
fn names_that_differ_only_in_invalid_bytes_are_two_entries() {
    let (cron, work) = dirs("names");
    std::fs::create_dir_all(work.join("in")).unwrap();
    for n in [b"a\xff".to_vec(), b"a\xfe".to_vec()] {
        let p = work.join("in").join(OsString::from_vec(n));
        std::fs::write(&p, "same").unwrap();
        set_mtime(&p, 1_700_000_000);
    }
    watched(&cron, &work, "folder:in");
    assert_eq!(w(&tick(&cron, 1))["baseline"], true);
    // Same size and time: as lossy text the two names are one entry, and the
    // listing would not change.
    std::fs::remove_file(work.join("in").join(OsString::from_vec(b"a\xfe".to_vec()))).unwrap();
    assert!(body_ran(&cron, &tick(&cron, 2)));
}

/// APFS takes only file names that are valid UTF-8 (`EILSEQ` otherwise), so on
/// macOS a watched folder never holds two names that differ only in invalid
/// bytes: the case above cannot arise there. If this fails, it can (#1414).
#[cfg(target_os = "macos")]
#[test]
fn names_with_invalid_bytes_cannot_exist() {
    let (_cron, work) = dirs("names");
    for n in [b"a\xff".to_vec(), b"a\xfe".to_vec()] {
        let e = std::fs::write(work.join(OsString::from_vec(n)), "same").unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EILSEQ), "{e}");
    }
}

#[test]
fn an_unreadable_subdirectory_is_an_entry_not_a_failed_check() {
    let (cron, work) = dirs("unreadable");
    let locked = work.join("in/locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("x"), "x").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let restore = || std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755));
    // Puts the mode back even when an assertion fails, so the test directory
    // can be removed afterwards.
    struct Restore<'a, F: Fn() -> std::io::Result<()>>(&'a F);
    impl<F: Fn() -> std::io::Result<()>> Drop for Restore<'_, F> {
        fn drop(&mut self) {
            let _ = (self.0)();
        }
    }
    let _restore = Restore(&restore);
    if std::fs::read_dir(&locked).is_ok() {
        // Running as root: nothing is unreadable.
        eprintln!("skipped: the directory stays readable for this user");
        return;
    }
    watched(&cron, &work, "folder:in");
    let r = tick(&cron, 1);
    assert_eq!(r.status, Some(RunStatus::Ok), "{:?}", r.usage);
    assert_eq!(w(&r)["baseline"], true);
    assert_eq!(w(&tick(&cron, 2))["changed"], false);
    // It becoming readable is a change.
    restore().unwrap();
    assert!(body_ran(&cron, &tick(&cron, 3)));
}

fn snapshot(cron: &Path) -> PathBuf {
    let id = sha256_hex(b"w");
    cron.join("watch").join(format!("{}.json", &id[..16]))
}

#[test]
fn the_snapshot_is_private_never_written_through_a_link_and_removed_with_the_job() {
    let (cron, work) = dirs("snap");
    std::fs::create_dir_all(work.join("in")).unwrap();
    std::fs::write(work.join("in/secret-name.txt"), "a").unwrap();
    watched(&cron, &work, "folder:in");
    tick(&cron, 1);
    let snap = snapshot(&cron);
    let mode = std::fs::metadata(&snap).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "the file holds names from the watched folder");
    // A planted link at the temporary name must not be written through.
    let victim = work.join("victim.txt");
    std::fs::write(&victim, "keep").unwrap();
    std::os::unix::fs::symlink(&victim, snap.with_extension("tmp")).unwrap();
    std::fs::write(work.join("in/b.txt"), "b").unwrap();
    assert!(body_ran(&cron, &tick(&cron, 2)));
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
    let kept = std::fs::read_to_string(&snap).unwrap();
    assert!(kept.contains("b.txt"), "{kept}");
    assert_eq!(
        std::fs::metadata(&snap).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // Removing the job deletes the names it kept.
    cron::update(&cron, "w", T + 10 * EVERY, |j| j.removed = true).unwrap();
    assert!(!snap.exists());
}
