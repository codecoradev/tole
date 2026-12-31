//! The sandbox inside a container (#1016): what the backend probe must try,
//! and what `tole doctor` says when a container stops it. The measured matrix
//! is in `docs/sandbox-design.md` section 13.1.

use super::Availability;
use std::path::Path;

/// The arguments of the probe's smoke run: the namespace, mount and capability
/// steps EVERY real launch takes (`bwrap_args_for`), over the whole filesystem
/// read-only. Neither less nor more. Less lies: a container that lets
/// namespaces be made but masks parts of `/proc` passes without `--proc` and
/// then fails each launch. More is worse, since "no backend" lets a default
/// `verify` run unsandboxed: so the network stays shared (`network = "host"`
/// launches make no network namespace; where only that step is refused, a
/// `none` launch fails closed) and nothing is mounted on `/tmp`, which may be
/// missing or a link on the host.
#[cfg(any(target_os = "linux", test))]
const SMOKE_ARGS: &[&str] = &[
    "--unshare-all",
    "--share-net",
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
    "true",
];

/// The smoke run. `true` is looked up in the absolute `PATH` entries only: a
/// relative one is the working directory, where a planted `./true` that fails
/// would turn the sandbox off. `/usr/bin` and `/bin` come last, for a `PATH`
/// that holds `bwrap` and not `true`: a launch does not need `true` (#1599).
#[cfg(target_os = "linux")]
pub(super) fn smoke(bwrap: &Path) -> std::process::Command {
    let mut c = std::process::Command::new(bwrap);
    c.args(SMOKE_ARGS)
        .env("PATH", smoke_path(std::env::var_os("PATH")));
    c
}

#[cfg(any(target_os = "linux", test))]
fn smoke_path(path: Option<std::ffi::OsString>) -> std::ffi::OsString {
    let path = path.unwrap_or_default();
    let kept = std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .chain(["/usr/bin".into(), "/bin".into()]);
    std::env::join_paths(kept).unwrap_or_default()
}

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
    } else if why.contains("cannot create a sandbox here") {
        "it does not let bubblewrap create namespaces or mounts (the seccomp profile, as a rule)"
    } else {
        "its bubblewrap does not work (the line above says why)"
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
