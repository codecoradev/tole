//! Which failures of the backend probe may pass on their own. The probe retries
//! them and never remembers them as the answer of this machine.

/// Whether a spawn error may pass on its own (no process slot, memory or file
/// descriptor, a signal): it says nothing about the host, so it is retried and
/// never cached as "no sandbox here".
pub(super) fn spawn_error(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{Interrupted, OutOfMemory, WouldBlock};
    matches!(e.kind(), WouldBlock | Interrupted | OutOfMemory)
        || matches!(e.raw_os_error(), Some(libc::EMFILE | libc::ENFILE))
}

/// bwrap's own message for a failure that may pass (EAGAIN, ENOMEM, EINTR, EMFILE:
/// momentary process, memory or descriptor pressure while it creates the namespace), as
/// opposed to a clean refusal ("user namespaces not permitted"). The strerror
/// texts, which bwrap prints verbatim.
pub(super) fn bwrap_message(stderr: &str) -> bool {
    [
        "Resource temporarily unavailable",
        "Cannot allocate memory",
        "Interrupted system call",
        "Too many open files",
    ]
    .iter()
    .any(|m| stderr.contains(m))
}

/// A bwrap killed by a signal (the OOM killer) did not answer.
#[cfg(target_os = "linux")]
pub(super) fn ended_by_signal(status: &std::process::ExitStatus) -> bool {
    status.code().is_none()
}

#[cfg(test)]
#[path = "../../tests/unit/sandbox_transient_tests.rs"]
mod tests;
