//! `tole cron create|edit --watch` (#1392) through the real binary: the flags,
//! the refusals and the `list` marker. The scheduler behaviour is in
//! `cron_watch.rs`.
#![cfg(all(unix, feature = "shell-tools"))]

mod common;
use common::TestDir;
use std::path::Path;
use std::process::Output;

fn tole(home: &Path, cron: &Path, work: &Path, args: &[&str]) -> Output {
    let mut cmd = common::hermetic_command(
        env!("CARGO_BIN_EXE_tole"),
        home,
        &[("TOLE_CRON_DIR", cron.to_str().unwrap())],
    );
    cmd.args(["cron"]).args(args).current_dir(work);
    cmd.output().unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn the_flags_save_show_and_keep_a_watch() {
    let (home, cron, work) = (
        TestDir::new("tole-watchcli-home"),
        TestDir::new("tole-watchcli-cron"),
        TestDir::new("tole-watchcli-work"),
    );
    let run = |args: &[&str]| tole(&home, &cron, &work, args);
    let create = |extra: &[&str], schedule: &str| {
        let mut a = vec!["create", schedule, "--script", "true", "--id", "j"];
        a.extend_from_slice(extra);
        run(&a)
    };
    // Refusals: the interval, a cron schedule, the target, the lone flag.
    for (extra, schedule, why) in [
        (vec!["--watch", "file:f"], "@every 4m", "between 5m and 1d"),
        (vec!["--watch", "file:f"], "0 9 * * *", "@every"),
        (
            vec!["--watch", "file:../f"],
            "@every 5m",
            "inside the workdir",
        ),
        (vec!["--watch", "socket:f"], "@every 5m", "unknown kind"),
        (vec!["--notify-on-no-change"], "@every 5m", "needs --watch"),
    ] {
        let o = create(&extra, schedule);
        assert!(!o.status.success(), "{extra:?} {schedule}");
        assert!(text(&o).contains(why), "{extra:?}: {}", text(&o));
    }
    assert!(text(&run(&["list"])).contains("no jobs"));
    let o = create(&["--watch", "file:feed.txt"], "@every 5m");
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&run(&["list"])).contains("[script watch file:feed.txt]"));
    // `edit` keeps the watch, and the flag turns the visible line on and off.
    for args in [
        vec!["edit", "j", "--name", "renamed"],
        vec!["edit", "j", "--notify-on-no-change"],
        vec!["edit", "j", "--notify-on-no-change=false"],
    ] {
        let o = run(&args);
        assert!(o.status.success(), "{args:?}: {}", text(&o));
        assert!(
            text(&run(&["list"])).contains("watch file:feed.txt"),
            "{args:?}"
        );
    }
    let ledger = std::fs::read_to_string(cron.join("jobs.jsonl")).unwrap();
    let last = ledger
        .lines()
        .rev()
        .find(|l| l.contains("\"kind\":\"job\""))
        .unwrap();
    assert!(last.contains("\"notify_on_no_change\":false"), "{last}");
    // The edit may not make it a plain job or turn the interval into cron.
    let o = run(&["edit", "j", "--schedule", "0 9 * * *"]);
    assert!(
        !o.status.success() && text(&o).contains("@every"),
        "{}",
        text(&o)
    );
}

#[test]
fn the_notify_flag_alone_is_true_and_takes_no_positional_argument() {
    let (home, cron, work) = (
        TestDir::new("tole-watchcli2-home"),
        TestDir::new("tole-watchcli2-cron"),
        TestDir::new("tole-watchcli2-work"),
    );
    let run = |args: &[&str]| tole(&home, &cron, &work, args);
    let o = run(&[
        "create",
        "@every 5m",
        "--script",
        "true",
        "--id",
        "j",
        "--watch",
        "file:f",
    ]);
    assert!(o.status.success(), "{}", text(&o));
    let notify = || {
        let ledger = std::fs::read_to_string(cron.join("jobs.jsonl")).unwrap();
        let last = ledger
            .lines()
            .rev()
            .find(|l| l.contains("\"kind\":\"job\""));
        last.unwrap().contains("\"notify_on_no_change\":true")
    };
    // The JOB after the flag is the job, not the flag's value.
    for (args, on) in [
        (vec!["edit", "--notify-on-no-change", "j"], true),
        (vec!["edit", "--notify-on-no-change=false", "j"], false),
        (vec!["edit", "j", "--notify-on-no-change"], true),
        (vec!["edit", "j", "--notify-on-no-change=false"], false),
    ] {
        let o = run(&args);
        assert!(o.status.success(), "{args:?}: {}", text(&o));
        assert_eq!(notify(), on, "{args:?}");
    }
}
