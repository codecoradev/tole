//! Unit tests of `sandbox::transient`, and of the probe that uses it (#748, #1591).

use super::*;
#[cfg(target_os = "linux")]
use crate::sandbox::{probe_once, Availability};

#[test]
fn only_spawn_errors_that_may_pass_are_transient() {
    use std::io::{Error, ErrorKind};
    use ErrorKind::{Interrupted, OutOfMemory, WouldBlock};
    for k in [WouldBlock, Interrupted, OutOfMemory] {
        assert!(spawn_error(&Error::from(k)), "{k:?}");
    }
    for no in [libc::EMFILE, libc::ENFILE] {
        assert!(spawn_error(&Error::from_raw_os_error(no)));
    }
    for k in [ErrorKind::NotFound, ErrorKind::PermissionDenied] {
        assert!(!spawn_error(&Error::from(k)), "{k:?}");
    }
}

#[test]
fn bwrap_messages_for_momentary_pressure_are_transient_and_a_refusal_is_not() {
    for m in [
        "bwrap: Creating new namespace failed: Resource temporarily unavailable",
        "bwrap: fork: Cannot allocate memory",
        "bwrap: x: Interrupted system call",
    ] {
        assert!(bwrap_message(m), "{m}");
    }
    for m in [
        "bwrap: No permissions to creating new namespace, likely because the kernel does not allow non-privileged user namespaces",
        "bwrap: setting up uid map: Permission denied",
        "",
    ] {
        assert!(!bwrap_message(m), "{m}");
    }
}

/// The smoke run's stderr decides: momentary pressure is transient, a clean
/// refusal is a definite negative (a fake `bwrap` that passes `--version`).
#[cfg(target_os = "linux")]
#[test]
fn the_smoke_runs_stderr_classifies_the_failure() {
    use std::os::unix::fs::PermissionsExt;
    let t = crate::test_dir::TestDir::new("tole-sbx-smoke");
    let classify = |name: &str, stderr: &str| {
        let dir = t.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bwrap");
        std::fs::write(
            &f,
            format!(
                "#!/bin/sh\ncase \"$1\" in --version) echo 'bubblewrap 0.9.0'; exit 0;; esac\n\
                 echo '{stderr}' >&2\nexit 1\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        probe_once(&f)
    };
    let (a, transient) = classify(
        "eagain",
        "bwrap: Creating new namespace failed: Resource temporarily unavailable",
    );
    assert!(transient && matches!(a, Availability::Unavailable(_)));
    let (a, transient) = classify("refused", "bwrap: No permissions to creating new namespace");
    assert!(!transient && matches!(a, Availability::Unavailable(_)));
}

/// A `bwrap` killed by a signal, at either step, did not answer.
#[cfg(target_os = "linux")]
#[test]
fn a_bwrap_ended_by_a_signal_is_transient() {
    use std::os::unix::fs::PermissionsExt;
    let t = crate::test_dir::TestDir::new("tole-sbx-signal");
    let version = "case \"$1\" in --version) echo 'bubblewrap 0.9.0'; exit 0;; esac\n";
    for (name, first) in [("version", ""), ("smoke", version)] {
        let f = t.join(name);
        std::fs::write(&f, format!("#!/bin/sh\n{first}kill -9 $$\n")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (a, transient) = probe_once(&f);
        assert!(transient, "{name}: {a:?}");
        assert!(matches!(a, Availability::Unavailable(_)), "{name}");
    }
}
