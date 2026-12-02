//! Change-watch jobs (#1392): `tole cron create --watch KIND:TARGET`. The
//! check runs first on a due tick; the body runs only when the fingerprint
//! changed. The first look is a baseline.
#![cfg(all(unix, feature = "shell-tools"))]

mod common;
use common::TestDir;
use std::path::Path;

use serde_json::Value;
use tole_cli::cron::watch::{self, Spec, WatchArgs};
use tole_cli::cron::{self, store, CreateSpec, EditSpec, RunRow, TickOptions};
use tole_core::ledger::{DeliveryStatus, Lease, RunStatus};

/// 2026-01-01T00:00:00Z.
const T: i64 = 1_767_225_600;
const EVERY: i64 = 300;
const OPTS: TickOptions = TickOptions::standalone(2);

fn dirs(tag: &str) -> (TestDir, TestDir) {
    (
        TestDir::new(&format!("tole-watch-{tag}-cron")),
        TestDir::new(&format!("tole-watch-{tag}-work")),
    )
}

/// A script job `id` (body: `echo ran`) that watches `what`.
fn spec(work: &Path, id: &str, what: &str, notify: bool) -> CreateSpec {
    let mut w = Spec::parse(what).unwrap();
    w.notify_on_no_change = notify;
    CreateSpec {
        id: Some(id.into()),
        schedule: "@every 5m".into(),
        script: Some("echo ran".into()),
        workdir: work.to_path_buf(),
        watch: Some(w),
        ..CreateSpec::default()
    }
}

fn watched(cron: &Path, work: &Path, what: &str) {
    cron::create(cron, spec(work, "w", what, false), T).unwrap();
}

/// The `n`th check after the job was saved at `T`.
fn at(n: i64) -> i64 {
    T + n * EVERY
}

fn tick(cron: &Path, t: i64) -> Vec<RunRow> {
    let before = cron::runs(cron, None).unwrap().len();
    cron::tick(cron, t, &OPTS).unwrap();
    cron::runs(cron, None).unwrap().split_off(before)
}

fn body_ran(cron: &Path, r: &RunRow) -> bool {
    std::fs::read_to_string(cron::tick::output_path(cron, &r.fire_id)).is_ok_and(|o| o == "ran\n")
}

fn w(r: &RunRow) -> &Value {
    &r.usage.as_ref().unwrap()["watch"]
}

#[test]
fn the_first_look_is_a_baseline_and_never_fires() {
    let (cron, work) = dirs("baseline");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    watched(&cron, &work, "file:feed.txt");
    assert!(tick(&cron, at(1) - 1).is_empty(), "not due yet");
    let runs = tick(&cron, at(1));
    assert_eq!(runs.len(), 1);
    let r = &runs[0];
    assert_eq!(r.status, Some(RunStatus::Ok));
    assert_eq!(w(r)["baseline"], true);
    assert_eq!(w(r)["changed"], false);
    assert!(!body_ran(&cron, r));
    assert!(w(r)["fp"].as_str().is_some_and(|f| f.len() == 64));
}

#[test]
fn a_change_fires_the_body_exactly_once() {
    let (cron, work) = dirs("fires");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    watched(&cron, &work, "file:feed.txt");
    tick(&cron, at(1));
    std::fs::write(work.join("feed.txt"), "two").unwrap();
    let runs = tick(&cron, at(2));
    assert_eq!(runs.len(), 1);
    assert!(body_ran(&cron, &runs[0]), "the body ran on the change");
    assert_eq!(w(&runs[0])["changed"], true);
    assert_eq!(runs[0].status, Some(RunStatus::Ok));
    // The same content again is not a new change.
    let again = tick(&cron, at(3));
    assert!(!body_ran(&cron, &again[0]));
    assert_eq!(w(&again[0])["changed"], false);
}

#[test]
fn a_tick_with_no_change_settles_ok_and_silent_without_a_runs_file() {
    let (cron, work) = dirs("silent");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    watched(&cron, &work, "file:feed.txt");
    tick(&cron, at(1));
    let r = tick(&cron, at(2)).remove(0);
    assert_eq!(r.status, Some(RunStatus::Ok));
    assert_eq!(w(&r)["changed"], false);
    assert_eq!(w(&r)["baseline"], false);
    assert!(
        !cron::tick::output_path(&cron, &r.fire_id).exists(),
        "no runs file for a tick that ran nothing"
    );
    let l = store::open_read(&cron).unwrap();
    let d: Vec<_> = l.state().deliveries(&r.fire_id).collect();
    assert_eq!(d.len(), 1);
    assert_eq!(
        d[0].status,
        DeliveryStatus::Skipped,
        "silent delivers nothing"
    );
    // The label shows what the check found.
    assert!(watch::status_word(r.status, r.usage.as_ref()).contains("watch: no change"));
}

#[test]
fn notify_on_no_change_delivers_a_visible_line() {
    let (cron, work) = dirs("notify");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    cron::create(&cron, spec(&work, "w", "file:feed.txt", true), T).unwrap();
    tick(&cron, at(1));
    let r = tick(&cron, at(2)).remove(0);
    assert_eq!(r.status, Some(RunStatus::Ok));
    assert!(!cron::tick::output_path(&cron, &r.fire_id).exists());
    let l = store::open_read(&cron).unwrap();
    let d: Vec<_> = l.state().deliveries(&r.fire_id).collect();
    assert_eq!(d[0].status, DeliveryStatus::Sent, "not silent");
}

#[test]
fn a_paused_job_does_not_check_or_fire() {
    let (cron, work) = dirs("paused");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    watched(&cron, &work, "file:feed.txt");
    tick(&cron, at(1));
    cron::update(&cron, "w", at(1) + 1, |j| j.paused = true).unwrap();
    std::fs::write(work.join("feed.txt"), "two").unwrap();
    assert!(tick(&cron, at(2)).is_empty());
}

#[test]
fn cron_run_is_unconditional_and_takes_no_baseline() {
    let (cron, work) = dirs("run");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    watched(&cron, &work, "file:feed.txt");
    let before = cron::runs(&cron, None).unwrap().len();
    cron::run_now(&cron, "w", T + 10, &OPTS).unwrap();
    let r = cron::runs(&cron, None).unwrap().split_off(before).remove(0);
    assert!(body_ran(&cron, &r), "run now ran the body with no change");
    assert!(r.usage.as_ref().unwrap().get("watch").is_none());
    // And the first scheduled look is still the baseline.
    let first = tick(&cron, T + 10 + EVERY).remove(0);
    assert_eq!(w(&first)["baseline"], true);
}

#[test]
fn edit_and_resume_rebaseline_instead_of_firing() {
    let (cron, work) = dirs("rebase");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    watched(&cron, &work, "file:feed.txt");
    tick(&cron, at(1));
    // A change while the owner edits the job is not a surprise run.
    std::fs::write(work.join("feed.txt"), "two").unwrap();
    let edit = EditSpec {
        name: Some("renamed".into()),
        ..EditSpec::default()
    };
    cron::edit(&cron, "w", edit, at(1) + 10).unwrap();
    let r = tick(&cron, at(1) + 10 + EVERY).remove(0);
    assert_eq!(w(&r)["baseline"], true, "edit re-baselines");
    assert!(!body_ran(&cron, &r));
    // The same for pause and resume.
    cron::update(&cron, "w", at(5), |j| j.paused = true).unwrap();
    std::fs::write(work.join("feed.txt"), "three").unwrap();
    cron::enable(&cron, "w", at(5) + 10).unwrap();
    let r = tick(&cron, at(5) + 10 + EVERY).remove(0);
    assert_eq!(w(&r)["baseline"], true, "resume re-baselines");
    assert!(!body_ran(&cron, &r));
    // After the new baseline a change fires again.
    std::fs::write(work.join("feed.txt"), "four").unwrap();
    let r = tick(&cron, at(5) + 10 + 2 * EVERY).remove(0);
    assert!(body_ran(&cron, &r));
}

#[test]
fn the_fingerprint_survives_a_restart() {
    let (cron, work) = dirs("restart");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    watched(&cron, &work, "file:feed.txt");
    tick(&cron, at(1));
    // A new ledger handle (a new process) reads the baseline from the ledger.
    let l = store::open_read(&cron).unwrap();
    let job = l.state().job("w").unwrap().job.clone();
    assert!(watch::prior(l.state(), &job).is_some());
    drop(l);
    assert_eq!(w(&tick(&cron, at(2))[0])["changed"], false);
    std::fs::write(work.join("feed.txt"), "two").unwrap();
    assert!(body_ran(&cron, &tick(&cron, at(3))[0]));
}

#[test]
fn a_run_cut_short_by_a_crash_fires_again() {
    let (cron, work) = dirs("crash");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    watched(&cron, &work, "file:feed.txt");
    tick(&cron, at(1));
    std::fs::write(work.join("feed.txt"), "two").unwrap();
    // The change was claimed by a process that died before it settled.
    let dead = Lease {
        pid: u32::MAX - 7,
        start_time: 1,
    };
    store::with_lock(&cron, |l| {
        let due = l.ready(at(2))?;
        l.claim(&due[0], dead, at(2))?.unwrap();
        Ok(())
    })
    .unwrap();
    // The interrupted run left no fingerprint: the next tick still sees a change.
    let r = tick(&cron, at(3));
    let fired = r.last().unwrap();
    assert!(body_ran(&cron, fired), "at-least-once for a change");
    assert_eq!(w(fired)["changed"], true);
}

#[test]
fn a_failed_check_is_an_error_run_and_keeps_the_baseline() {
    let (cron, work) = dirs("failed");
    std::fs::write(work.join("feed.txt"), "one\n").unwrap();
    watched(&cron, &work, "command:cat feed.txt");
    tick(&cron, at(1));
    // The command exits non-zero: an error, never a change, and no body.
    std::fs::remove_file(work.join("feed.txt")).unwrap();
    let r = tick(&cron, at(2)).remove(0);
    assert_eq!(r.status, Some(RunStatus::Error));
    assert_eq!(w(&r)["check_failed"], true);
    assert!(!body_ran(&cron, &r));
    let out = std::fs::read_to_string(cron::tick::output_path(&cron, &r.fire_id)).unwrap();
    assert!(out.contains("watch check failed"), "{out}");
    assert!(watch::status_word(r.status, r.usage.as_ref()).contains("check failed"));
    // The same output as the baseline is no change: the baseline was kept.
    std::fs::write(work.join("feed.txt"), "one\n").unwrap();
    let r = tick(&cron, at(3)).remove(0);
    assert_eq!(r.status, Some(RunStatus::Ok));
    assert_eq!(w(&r)["changed"], false);
    assert_eq!(w(&r)["baseline"], false, "not a new baseline either");
    // A different output is a change.
    std::fs::write(work.join("feed.txt"), "two\n").unwrap();
    assert!(body_ran(&cron, &tick(&cron, at(4))[0]));
}

#[test]
fn a_command_that_times_out_is_a_check_error() {
    let (cron, work) = dirs("timeout");
    let mut s = spec(&work, "w", "command:sleep 5", false);
    s.timeout_secs = Some(1);
    cron::create(&cron, s, T).unwrap();
    let r = tick(&cron, at(1)).remove(0);
    assert_eq!(r.status, Some(RunStatus::Error));
    assert_eq!(w(&r)["check_failed"], true);
}

#[test]
fn a_missing_file_is_a_check_error() {
    let (cron, work) = dirs("missing");
    watched(&cron, &work, "file:nope.txt");
    let r = tick(&cron, at(1)).remove(0);
    assert_eq!(r.status, Some(RunStatus::Error));
    assert!(!body_ran(&cron, &r));
}

#[test]
fn a_folder_change_is_seen_by_name_size_and_time() {
    let (cron, work) = dirs("folder");
    std::fs::create_dir_all(work.join("in/sub")).unwrap();
    std::fs::write(work.join("in/a.txt"), "a").unwrap();
    watched(&cron, &work, "folder:in");
    assert_eq!(w(&tick(&cron, at(1))[0])["baseline"], true);
    assert_eq!(w(&tick(&cron, at(2))[0])["changed"], false);
    std::fs::write(work.join("in/sub/b.txt"), "b").unwrap();
    assert!(body_ran(&cron, &tick(&cron, at(3))[0]), "a new nested file");
    std::fs::write(work.join("in/a.txt"), "aaaa").unwrap();
    assert!(body_ran(&cron, &tick(&cron, at(4))[0]), "a changed size");
    std::fs::remove_file(work.join("in/sub/b.txt")).unwrap();
    assert!(body_ran(&cron, &tick(&cron, at(5))[0]), "a removed file");
}

#[test]
fn edit_keeps_the_watch_and_the_flags_change_it() {
    let (cron, work) = dirs("edit");
    watched(&cron, &work, "folder:in");
    let kept = |f: &dyn Fn(&Spec)| {
        let l = store::open_read(&cron).unwrap();
        let spec = watch::of(&l.state().job("w").unwrap().job)
            .unwrap()
            .unwrap();
        f(&spec);
    };
    let name = EditSpec {
        name: Some("n".into()),
        ..EditSpec::default()
    };
    cron::edit(&cron, "w", name, T + 1).unwrap();
    kept(&|s| {
        assert_eq!((s.kind, s.target.as_str()), (watch::Kind::Folder, "in"));
        assert!(!s.notify_on_no_change);
    });
    let notify = EditSpec {
        watch: WatchArgs {
            notify_on_no_change: Some(true),
            ..WatchArgs::default()
        },
        ..EditSpec::default()
    };
    cron::edit(&cron, "w", notify, T + 2).unwrap();
    kept(&|s| assert!(s.notify_on_no_change));
    // A name edit after that keeps both.
    let name = EditSpec {
        name: Some("m".into()),
        ..EditSpec::default()
    };
    cron::edit(&cron, "w", name, T + 3).unwrap();
    kept(&|s| assert!(s.notify_on_no_change && s.target == "in"));
    // `--watch` replaces what is watched.
    let other = EditSpec {
        watch: WatchArgs {
            watch: Some("file:x.txt".into()),
            ..WatchArgs::default()
        },
        ..EditSpec::default()
    };
    cron::edit(&cron, "w", other, T + 4).unwrap();
    kept(&|s| assert_eq!((s.kind, s.target.as_str()), (watch::Kind::File, "x.txt")));
    // The flag alone on a job that watches nothing is refused.
    cron::create(
        &cron,
        CreateSpec {
            id: Some("plain".into()),
            ..plain(&work)
        },
        T,
    )
    .unwrap();
    let lone = EditSpec {
        watch: WatchArgs {
            notify_on_no_change: Some(true),
            ..WatchArgs::default()
        },
        ..EditSpec::default()
    };
    assert!(cron::edit(&cron, "plain", lone, T + 5).is_err());
}

fn plain(work: &Path) -> CreateSpec {
    CreateSpec {
        schedule: "@every 5m".into(),
        script: Some("true".into()),
        workdir: work.to_path_buf(),
        ..CreateSpec::default()
    }
}

#[test]
fn the_check_interval_is_five_minutes_to_one_day() {
    let (cron, work) = dirs("interval");
    let with = |schedule: &str| {
        let mut s = spec(&work, "i", "file:f", false);
        s.schedule = schedule.into();
        cron::create(&cron, s, T)
    };
    for bad in [
        "@every 4m",
        "@every 2d",
        "@every 1d1m",
        "*/10 * * * *",
        "@hourly",
    ] {
        let e = with(bad).unwrap_err().to_string();
        assert!(e.contains("--watch"), "{bad}: {e}");
    }
    assert!(with("@every 5m").is_ok());
    cron::update(&cron, "i", T + 1, |j| j.removed = true).unwrap();
    assert!(with("@every 1d").is_ok());
    // An edit is held to the same rule.
    let slow = EditSpec {
        schedule: Some("@every 1m".into()),
        ..EditSpec::default()
    };
    assert!(cron::edit(&cron, "i", slow, T + 2).is_err());
}

#[test]
fn list_and_runs_label_a_watch_job() {
    let (cron, work) = dirs("label");
    std::fs::write(work.join("feed.txt"), "one").unwrap();
    watched(&cron, &work, "file:feed.txt");
    let rows = cron::list(&cron).unwrap();
    assert_eq!(rows[0].watch.as_deref(), Some("file:feed.txt"));
    let r = tick(&cron, at(1)).remove(0);
    assert!(watch::status_word(r.status, r.usage.as_ref()).contains("watch: baseline"));
    assert_eq!(watch::status_word(Some(RunStatus::Ok), None), "ok");
}
