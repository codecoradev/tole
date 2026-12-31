//! Unit tests of `sandbox::container` (#1016).

use super::*;
use crate::sandbox::{builtin_profile, bwrap_args};

fn no(why: &str) -> Availability {
    Availability::Unavailable(why.into())
}

/// The flags of a launch in `profile`, without its path arguments.
fn launch_flags(profile: &crate::sandbox::Profile) -> Vec<String> {
    let real = bwrap_args(profile, None, None, Path::new("/bin/true"), &[]);
    let real: Vec<&str> = real.iter().filter_map(|a| a.to_str()).collect();
    let end = real.iter().position(|a| *a == "--").unwrap();
    let flags = real[..end].iter().filter(|a| a.starts_with("--"));
    flags.map(|f| f.to_string()).collect()
}

/// The smoke run takes the steps every launch takes: fewer and a host that
/// refuses one counts as usable, more and a host where launches work counts as
/// having no sandbox (and a default `verify` then runs unsandboxed).
#[test]
fn the_smoke_run_is_neither_weaker_nor_stricter_than_a_launch() {
    let mut profile = builtin_profile("strict").expect("a built-in profile");
    profile.network = crate::sandbox::Network::Host;
    let host = launch_flags(&profile);
    profile.network = crate::sandbox::Network::None;
    let none = launch_flags(&profile);
    // Weaker: these launch flags only bind host paths that exist, set
    // variables, or mount on bwrap's own empty root.
    let own = ["--ro-bind-try", "--setenv", "--chdir", "--tmpfs"];
    for f in host.iter().filter(|f| !own.contains(&f.as_str())) {
        assert!(SMOKE_ARGS.contains(&f.as_str()), "the smoke run lacks {f}");
    }
    // Stricter: no step a host-network launch does not take, `--ro-bind / /`
    // (the view that makes `true` findable) aside.
    for f in SMOKE_ARGS.iter().filter(|a| a.starts_with("--")) {
        assert!(*f == "--ro-bind" || host.iter().any(|h| h == f), "{f}");
    }
    // The network namespace is the one step only `none` takes.
    assert!(!none.iter().any(|f| f == "--share-net"));
}

#[test]
fn true_is_never_looked_up_in_a_relative_path_entry() {
    let got = smoke_path(Some(".::bin:/opt/a:./x:/opt/b".into()));
    assert_eq!(got, std::ffi::OsString::from("/opt/a:/opt/b:/usr/bin:/bin"));
    // #1599: `true` is found without a `PATH`, or with one that lacks it.
    assert_eq!(smoke_path(None), std::ffi::OsString::from("/usr/bin:/bin"));
}

/// A planted `true` in the working directory cannot turn a working sandbox off.
#[cfg(target_os = "linux")]
#[test]
fn the_smoke_command_carries_only_absolute_entries() {
    let c = smoke(Path::new("/usr/bin/bwrap"));
    let path = c.get_envs().find(|(k, _)| *k == "PATH").and_then(|e| e.1);
    let path = path.expect("PATH is set");
    assert!(std::env::split_paths(path).all(|p| p.is_absolute()));
}

#[test]
fn the_note_names_the_cause_and_both_ways_out() {
    for (why, cause) in [
        ("bubblewrap 0.4.1 is too old", "does not work"),
        (
            "bubblewrap (bwrap) is not on an absolute PATH entry; install",
            "not installed",
        ),
        (
            "bwrap cannot create a sandbox here: bwrap: Can't mount proc on /newroot/proc: Operation not permitted",
            "masks parts of /proc",
        ),
        (
            "bwrap cannot create a sandbox here: bwrap: No permissions to create new namespace",
            "seccomp profile",
        ),
        (
            "bwrap cannot create a sandbox here: bwrap: pivot_root: Operation not permitted",
            "seccomp profile",
        ),
    ] {
        let l = note(&no(why), true).expect(why);
        assert!(
            l.starts_with("sandbox: this is a container") && l.contains(cause),
            "{l}"
        );
        assert!(
            l.contains("[sandbox.consumers]") && l.contains("docs/container.md"),
            "{l}"
        );
        // `tole doctor` fails on an ERROR line; this one only explains.
        assert!(!l.contains("ERROR"), "{l}");
    }
}

#[test]
fn no_note_outside_a_container_or_with_a_working_sandbox() {
    assert_eq!(note(&no("no bwrap"), false), None);
    let ok = Availability::Usable {
        bwrap: "/usr/bin/bwrap".into(),
        version: "0.9.0".into(),
    };
    assert_eq!(note(&ok, true), None);
}
