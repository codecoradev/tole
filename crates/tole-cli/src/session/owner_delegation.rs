//! The delegation setup the OWNER configured for server sessions (#994).
//!
//! `tole serve` and `tole acp` read the owner's profiles and `[delegation]`
//! limits once, at startup, from the USER config, and install them here. A
//! server session and a server mission read the setup from here only: never
//! from a request, a session override or the served repository. It is set at
//! most once. Having it only makes `delegate` and `discuss` available: every
//! call is still `Risk::Write` behind the face's approver and every cap applies.

use std::sync::OnceLock;

use crate::delegate::Setup;

static OWNER: OnceLock<Setup> = OnceLock::new();

/// Installs the owner's setup, once at startup. A second call is ignored: the
/// setup cannot be replaced while sessions run.
pub fn set(setup: Setup) {
    let _ = OWNER.set(setup);
}

/// The owner's setup. An unset cell is an error, never a silent default that
/// would drop the owner's `[delegation]` limits.
pub fn require() -> Result<&'static Setup, String> {
    // Lib unit tests open sessions without an entrypoint: the empty setup.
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

/// The allow list a server session hands its delegation host, the ceiling of
/// every child's own list (#994). A child must not inherit an entry that lets
/// it start more children without an approval (`agent_start` is the alias of
/// `delegate`, and a classic child used to have no agent tools). When a
/// positive pattern, a glob included, covers a spawning tool, the list gets a
/// deny of each; denies win and are inherited. Any other list is returned as is.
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
