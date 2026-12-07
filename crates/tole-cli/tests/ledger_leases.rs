//! Leases of delegated children (`ledger_file`): moved from the module tests of
//! `delegation/ledger_file.rs` (same test names) to keep that file under the
//! size guard; they use only its public functions.

#![cfg(any(target_os = "linux", target_os = "macos"))]

mod common;
use tole_cli::ledger_file::{lease_alive, lease_of, own_lease};
use tole_core::ledger::Lease;

/// An exited child its parent never reaped (a detached delegated or
/// agent child) is a zombie: not alive, so recovery can settle it.
#[test]
fn an_unreaped_exited_child_is_not_alive() {
    let child = std::process::Command::new("true").spawn().unwrap();
    let lease = lease_of(child.id());
    common::wait_until(
        common::WAIT,
        "the exited child to stop counting as alive",
        || !lease_alive(&lease),
    );
    assert!(lease_alive(&own_lease()), "this process is alive");
    drop(child); // never waited: stays a zombie until the test ends
}

/// A live process under a lease with its real start time is alive; the
/// same pid with another start time is a reused pid, not the owner; and
/// once the process is gone and reaped the lease is not alive.
#[test]
fn a_live_child_is_alive_only_with_its_own_start_time() {
    let mut child = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let lease = lease_of(child.id());
    assert_ne!(
        lease.start_time, 0,
        "the start time of a live child is known"
    );
    assert!(lease_alive(&lease), "the live child");
    let reused = Lease {
        start_time: lease.start_time + 1,
        ..lease
    };
    assert!(!lease_alive(&reused), "the same pid, another start time");
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(!lease_alive(&lease), "the reaped child");
}
