//! The sandbox inside a container (#1016): what the backend probe must try,
//! and what `tole doctor` says when a container stops it. The measured matrix
//! is in `docs/sandbox-design.md` section 13.1.

use super::Availability;
use std::path::Path;

/// The arguments of the probe's smoke run: every namespace, mount and
/// capability step of a real launch (`bwrap_args_for`) over the whole
/// filesystem read-only. A shorter run lies: a container that lets namespaces
/// be made but masks parts of `/proc` passes without `--proc` and then fails
/// each real launch.
#[cfg(any(target_os = "linux", test))]
pub(super) const SMOKE_ARGS: &[&str] = &[
    "--unshare-all",
    "--unshare-user",
    "--disable-userns",
    "--cap-drop",
    "ALL",
    "--new-session",
    "--die-with-parent",
    "--ro-bind",
    "/",
    "/",
    "--proc",
    "/proc",
    "--dev",
    "/dev",
    "--tmpfs",
    "/tmp",
    "true",
];

/// Whether this process runs in a container, as far as its runtime says so:
/// Docker's and Podman's marker files, or the `container` variable. Only
/// words a message; nothing is allowed or refused by it.
fn detected() -> bool {
    ["/.dockerenv", "/run/.containerenv"]
        .iter()
        .any(|p| Path::new(p).exists())
        || std::env::var_os("container").is_some_and(|v| !v.is_empty())
}

/// The `tole doctor` line for a container without a working sandbox.
pub(super) fn doctor_note(avail: &Availability) -> Option<String> {
    note(avail, detected())
}

fn note(avail: &Availability, in_container: bool) -> Option<String> {
    let Availability::Unavailable(why) = avail else {
        return None;
    };
    if !in_container {
        return None;
    }
    let cause = if why.contains("not on an absolute PATH entry") {
        "bubblewrap is not installed in it, and a default container would refuse it anyway"
    } else if why.contains("mount proc") {
        "it masks parts of /proc, so the sandbox cannot mount its own"
    } else {
        "it does not let bubblewrap create namespaces or mounts (the seccomp profile, as a rule)"
    };
    Some(format!(
        "sandbox: this is a container and {cause}. The container is then the only boundary around \
         commands: say so with \"off\" under [sandbox.consumers], or relax the container for the \
         sandbox (docs/container.md, \"The command sandbox inside the container\")"
    ))
}

#[cfg(test)]
#[path = "../../tests/unit/sandbox_container_tests.rs"]
mod tests;
