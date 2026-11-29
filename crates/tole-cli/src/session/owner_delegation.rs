//! The delegation setup the OWNER configured for server sessions (#994).
//!
//! `tole serve` and `tole acp` read the owner's profiles and `[delegation]`
//! limits once, at startup, from the USER config (the merged config already
//! takes both from the user layer only: a served repository cannot set them),
//! and install them here. A server session
//! ([`crate::session::host::open_session_with`]) and a server mission read the
//! setup from here and from nowhere else: not from a request, a header, the
//! session's overrides or the served repository. It is set at most once,
//! before the first session opens, and cannot be changed afterwards.
//!
//! Having the setup only makes `delegate` and `discuss` available: every call
//! is still `Risk::Write` behind the face's approver, every cap of the
//! delegation tree and the machine guard applies, and a delegated child's own
//! approvals go to the durable queue the `/approvals` routes answer.

use std::sync::OnceLock;

use crate::delegate::Setup;

static OWNER: OnceLock<Setup> = OnceLock::new();

/// Installs the owner's setup, once at startup. A second call is ignored: the
/// setup cannot be replaced while sessions run.
pub fn set(setup: Setup) {
    let _ = OWNER.set(setup);
}

/// The owner's setup. An unset cell is an error for a session host, never a
/// silent default: a default would drop the owner's `[delegation]` limits for
/// an entrypoint that forgot to install them.
pub fn require() -> Result<&'static Setup, String> {
    // Unit tests of the lib open sessions without an entrypoint: they get the
    // empty setup (no data dir, so no delegation host).
    #[cfg(test)]
    let setup = Some(OWNER.get_or_init(Setup::default));
    #[cfg(not(test))]
    let setup = OWNER.get();
    setup.ok_or_else(|| {
        "the owner's delegation setup is not configured: the entrypoint must call \
         session::owner_delegation::set before opening a session"
            .to_string()
    })
}

/// The tools that start a child: `agent_start` is the alias of `delegate`.
const SPAWNING: [&str; 3] = ["agent_start", "delegate", "discuss"];

/// The allow list a server session hands to its delegation host, which makes
/// it the ceiling of every child's own list (#994). A child must not inherit an
/// entry that lets it start more children without an approval: before this,
/// the classic `agent_start` child had no agent tools at all, so an owner's
/// `--allow agent_start` only ever covered the session itself. When any
/// positive pattern (a glob such as `*` or `agent_*` included) covers a
/// spawning tool, the child's list gets a deny of each, which wins and is
/// inherited by its own children. Nothing else changes, and a list that allows
/// no spawning tool is returned as it is, so the child still asks the owner.
pub fn inheritable(allow: &[String]) -> Vec<String> {
    use tole_core::approval::{glob_match, COMMAND_PATTERN_PREFIX, DENY_PREFIX, WORKSPACE_GUARD};
    let spawns = allow.iter().any(|p| {
        let name = p.strip_suffix(WORKSPACE_GUARD).unwrap_or(p);
        !p.starts_with(DENY_PREFIX)
            && !p.starts_with(COMMAND_PATTERN_PREFIX)
            && SPAWNING.iter().any(|t| glob_match(name, t))
    });
    let mut out = allow.to_vec();
    if spawns {
        out.extend(SPAWNING.iter().map(|t| format!("{DENY_PREFIX}{t}")));
    }
    out
}
