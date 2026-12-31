//! #1516: every `tole` that rewrites the user config does it under one lock,
//! so concurrent edits lose nothing.

mod common;

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::TestDir;
use tole_cli::approval_grant::{add_allow, Saved};
use tole_cli::config::user_edit::{edit, UserConfigLock};

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

fn allow(p: &Path) -> Vec<String> {
    let mut v = tole_cli::config::parse(&read(p), p)
        .unwrap()
        .allow
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn concurrent_grants_lose_no_pattern() {
    let d = TestDir::new("config-lock-threads");
    let p = d.path().join("tole/config.toml");
    std::thread::scope(|s| {
        for t in 0..4 {
            let p = &p;
            s.spawn(move || {
                for i in 0..4 {
                    assert_eq!(
                        add_allow(p, None, &format!("t{t}_{i}")).unwrap(),
                        Saved::Added
                    );
                }
            });
        }
    });
    let want: Vec<String> = (0..4)
        .flat_map(|t| (0..4).map(move |i| format!("t{t}_{i}")))
        .collect();
    assert_eq!(allow(&p), want);
}

/// Real processes, two commands and a grant, all on the same file
/// (`tole hook` needs the `shell-tools` feature).
#[cfg(feature = "shell-tools")]
#[test]
fn concurrent_processes_lose_no_edit() {
    let d = TestDir::new("config-lock-processes");
    let home = d.path().join("home");
    let p = home.join("tole/config.toml");
    let spawn = |args: &[&str]| {
        common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &home, &[])
            .args(args)
            .current_dir(d.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let mut kids = Vec::new();
    for i in 0..4 {
        let (route, server) = (format!("r{i}"), format!("s{i}"));
        kids.push(spawn(&[
            "hook",
            "add",
            &route,
            "--key-env",
            "K",
            "--job",
            "j",
        ]));
        kids.push(spawn(&["sandbox", "set", &server, "--profile", "strict"]));
        add_allow(&p, None, &format!("g{i}")).unwrap();
    }
    for k in kids {
        let o = k.wait_with_output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    let cfg = tole_cli::config::parse(&read(&p), &p).unwrap();
    assert_eq!(cfg.hooks.unwrap().len(), 4);
    assert_eq!(cfg.sandbox.unwrap().servers.unwrap().len(), 4);
    assert_eq!(allow(&p), ["g0", "g1", "g2", "g3"]);
}

/// The interleaving that used to lose an edit, forced: the holder writes after
/// the waiter has read the old text, and the waiter plans again on the new one.
#[test]
fn an_edit_that_waited_is_planned_again_on_the_new_text() {
    let d = TestDir::new("config-lock-replan");
    let p = d.path().join("config.toml");
    std::fs::write(&p, "a").unwrap();
    let lock = UserConfigLock::acquire(&p).unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|s| {
        let waiter = s.spawn(|| {
            edit(&p, move |old| {
                tx.send(()).unwrap();
                Ok((Some(format!("{old}+waiter")), ()))
            })
        });
        rx.recv().unwrap(); // the waiter has read "a"
        std::fs::write(&p, "a+holder").unwrap();
        drop(lock);
        waiter.join().unwrap().unwrap();
    });
    assert_eq!(read(&p), "a+holder+waiter");
}

#[test]
fn a_lock_that_stays_taken_is_an_error_not_a_hang() {
    let d = TestDir::new("config-lock-timeout");
    let p = d.path().join("config.toml");
    let held = UserConfigLock::acquire(&p).unwrap();
    let start = Instant::now();
    let e = UserConfigLock::acquire_within(&p, Duration::from_millis(100)).unwrap_err();
    assert!(start.elapsed() >= Duration::from_millis(100));
    let e = format!("{e:#}");
    assert!(e.contains("another tole process"), "{e}");
    assert!(e.contains("config.toml.lock"), "{e}");
    assert!(add_allow(&p, None, "x").is_err(), "the grant gives up too");
    assert!(!p.exists());
    drop(held);
    assert_eq!(add_allow(&p, None, "x").unwrap(), Saved::Added);
}

/// A text editor takes no lock: the re-read before the rename still sees it.
#[test]
fn a_change_by_a_program_without_the_lock_is_not_overwritten() {
    let d = TestDir::new("config-lock-editor");
    let p = d.path().join("config.toml");
    std::fs::write(&p, "old").unwrap();
    let saves = std::cell::Cell::new(0);
    let e = edit(&p, |old| {
        // The editor saves while the edit is planned, each time.
        saves.set(saves.get() + 1);
        std::fs::write(&p, format!("save {}", saves.get())).unwrap();
        Ok((Some(format!("{old}+tole")), ()))
    })
    .unwrap_err();
    assert!(e.to_string().contains("changed while"), "{e}");
    assert_eq!(read(&p), "save 2");
}

#[test]
fn a_no_op_or_a_refusal_needs_no_lock_and_creates_nothing() {
    let d = TestDir::new("config-lock-noop");
    let p = d.path().join("config.toml");
    std::fs::write(&p, "allow = [\"x\"]\n").unwrap();
    // The sidecar cannot be opened, as in a directory that cannot be written.
    std::fs::create_dir(UserConfigLock::path_for(&p)).unwrap();
    assert_eq!(add_allow(&p, None, "x").unwrap(), Saved::AlreadyThere);
    let e = format!("{:#}", add_allow(&p, None, "y").unwrap_err());
    assert!(e.contains("config.toml.lock"), "{e}");
    assert_eq!(allow(&p), ["x"]);

    let absent = d.path().join("none/config.toml");
    assert!(tole_cli::hook_cli::remove(&absent, "r").is_err());
    assert!(!absent.parent().unwrap().exists());
}

#[cfg(unix)]
#[test]
fn the_sidecar_is_private_and_a_planted_link_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let d = TestDir::new("config-lock-link");
    let p = d.path().join("config.toml");
    add_allow(&p, None, "x").unwrap();
    let mode = |f: &Path| std::fs::metadata(f).unwrap().permissions().mode() & 0o777;
    let lock = UserConfigLock::path_for(&p);
    assert_eq!((mode(&lock), mode(&p)), (0o600, 0o600));
    assert_eq!(read(&lock), "");

    std::fs::remove_file(&lock).unwrap();
    let target = d.path().join("elsewhere");
    std::os::unix::fs::symlink(&target, &lock).unwrap();
    assert!(add_allow(&p, None, "y").is_err());
    assert!(!target.exists(), "the link was not followed");
    assert_eq!(allow(&p), ["x"]);
}

/// `tole hook` and `tole sandbox set` used to write a fresh 0644 file.
#[cfg(unix)]
#[test]
fn an_edit_keeps_the_mode_of_the_config() {
    use std::os::unix::fs::PermissionsExt;
    let d = TestDir::new("config-lock-mode");
    let p = d.path().join("config.toml");
    std::fs::write(&p, "").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
    tole_cli::sandbox_cmd::set(&p, "srv", "strict").unwrap();
    let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

/// #1599: 0640 stayed 0600 under a strict umask. The umask belongs to the whole
/// process, so the edit runs in one of its own.
#[cfg(unix)]
#[test]
fn an_edit_keeps_the_mode_under_a_strict_umask() {
    use std::os::unix::fs::PermissionsExt;
    let d = TestDir::new("config-lock-umask");
    let home = d.path().join("home");
    let p = home.join("tole/config.toml");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
    let out = common::hermetic_command("/bin/sh", &home, &[])
        .args([
            "-c",
            "umask 077; exec \"$0\" sandbox set srv --profile strict",
        ])
        .arg(env!("CARGO_BIN_EXE_tole"))
        .current_dir(d.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(read(&p).contains("srv"), "{}", read(&p));
    let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640);
}

/// The new file keeps the group of the old one, so its group bits still mean the
/// same group. Needs a second group: root has every one, others may have none.
#[cfg(unix)]
#[test]
fn an_edit_keeps_the_group_of_the_config() {
    use std::os::unix::fs::{chown, MetadataExt, PermissionsExt};
    let d = TestDir::new("config-lock-group");
    let p = d.path().join("config.toml");
    std::fs::write(&p, "").unwrap();
    let other = std::fs::metadata(&p).unwrap().gid() + 1;
    if chown(&p, None, Some(other)).is_err() {
        return;
    }
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
    tole_cli::sandbox_cmd::set(&p, "srv", "strict").unwrap();
    let m = std::fs::metadata(&p).unwrap();
    assert_eq!((m.gid(), m.mode() & 0o777), (other, 0o640));
}

/// #1599: a waiter whose lock file was deleted does not take the orphan while
/// another process holds the file now at the path.
#[cfg(unix)]
#[test]
fn a_deleted_lock_file_does_not_let_two_edits_in() {
    let d = TestDir::new("config-lock-deleted");
    let p = d.path().join("config.toml");
    let first = UserConfigLock::acquire(&p).unwrap();
    std::thread::scope(|s| {
        let waiter = s.spawn(|| UserConfigLock::acquire_within(&p, Duration::from_millis(900)));
        // Long enough for the waiter to have opened the first file. When it has
        // not, it waits on the new one, and the outcome is the same.
        std::thread::sleep(Duration::from_millis(200));
        std::fs::remove_file(UserConfigLock::path_for(&p)).unwrap();
        let second = UserConfigLock::acquire(&p).unwrap();
        drop(first);
        let got = waiter.join().unwrap();
        assert!(got.is_err(), "two holders at once");
        drop(second);
    });
    UserConfigLock::acquire_within(&p, Duration::from_millis(100)).unwrap();
}
