use super::*;

/// The start time of this process is readable, and stable.
#[test]
fn this_process_has_a_stable_start_time() {
    let pid = std::process::id();
    let first = start_time(pid).expect("the start time of this process");
    assert_ne!(first, 0);
    assert_eq!(start_time(pid), Some(first));
    assert_eq!(own_lease().start_time, first);
}

/// macOS wrote 0 in every lease before #1170 (it could not read a start
/// time), and those leases may still be in a ledger, a cron status file
/// or the machine-guard registry. A live owner must not be declared a
/// reused pid because of that 0.
#[cfg(target_os = "macos")]
#[test]
fn a_lease_recorded_without_a_start_time_still_counts_a_live_owner() {
    let mut child = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let legacy = Lease {
        pid: child.id(),
        start_time: 0,
    };
    assert!(lease_alive(&legacy), "a live child with a legacy lease");
    let own = Lease {
        pid: std::process::id(),
        start_time: 0,
    };
    assert!(lease_alive(&own), "this process with a legacy lease");
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(!lease_alive(&legacy), "the legacy lease of a dead child");
}

/// On Linux a recorded 0 is still compared, as before #1170.
#[cfg(target_os = "linux")]
#[test]
fn on_linux_a_recorded_zero_is_still_compared() {
    assert!(!same_start(0, Some(5)));
    assert!(same_start(5, Some(5)));
    assert!(same_start(0, None));
}
