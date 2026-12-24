//! Unit tests of `sandbox::container` (#1016).

use super::*;
use crate::sandbox::{builtin_profile, bwrap_args};

fn no(why: &str) -> Availability {
    Availability::Unavailable(why.into())
}

/// The probe must fail wherever a launch would: each flag a launch always
/// passes that can be refused is in the smoke run too.
#[test]
fn the_smoke_run_takes_every_step_of_a_real_launch() {
    let profile = builtin_profile("server").expect("a built-in profile");
    let real = bwrap_args(&profile, None, None, Path::new("/bin/true"), &[]);
    let real: Vec<&str> = real.iter().filter_map(|a| a.to_str()).collect();
    let end = real.iter().position(|a| *a == "--").unwrap();
    // Not a step the kernel or a container can refuse on its own.
    let harmless = ["--ro-bind-try", "--setenv", "--chdir", "--share-net"];
    let flags = real[..end].iter().filter(|a| a.starts_with("--"));
    for f in flags.filter(|f| !harmless.contains(f)) {
        assert!(SMOKE_ARGS.contains(f), "the smoke run lacks {f}");
    }
}

#[test]
fn the_note_names_the_cause_and_both_ways_out() {
    for (why, cause) in [
        (
            "bubblewrap (bwrap) is not on an absolute PATH entry; install",
            "not installed",
        ),
        (
            "bwrap: Can't mount proc on /newroot/proc: Operation not permitted",
            "masks parts of /proc",
        ),
        (
            "bwrap: No permissions to create new namespace",
            "seccomp profile",
        ),
        (
            "bwrap: pivot_root: Operation not permitted",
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
