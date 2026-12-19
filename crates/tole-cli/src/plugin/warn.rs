//! `tole doctor` warnings for MCP servers (#600): an unpinned launcher, a
//! third-party stdio server no sandbox applies to, and a broad secret grant.
//! Pure: the host passes what it knows.

use std::collections::BTreeMap;

use tole_core::plugin_launcher::unpinned_launcher;
use tole_core::plugin_lock::{tier_of, LockEntry, Tier};
use tole_core::sandbox::{Availability, Mode, Policy};

/// A server as configured (`--mcp-server` or `mcp_server`).
#[derive(Debug, Clone)]
pub struct Configured {
    pub name: String,
    /// The program and arguments of a stdio server; `None` for a URL.
    pub stdio: Option<(String, Vec<String>)>,
}

/// More secrets than this on one server is a broad grant.
pub const BROAD_GRANT: usize = 3;

/// One line per finding, each starting with `  ! `.
pub fn warnings(
    lock: &BTreeMap<String, LockEntry>,
    servers: &[Configured],
    first_party: &[String],
    sandbox: Option<&Policy>,
    backend: &Availability,
) -> Vec<String> {
    let mut out = Vec::new();
    for s in servers {
        let entry = lock.get(&s.name);
        let tier = tier_of(&s.name, entry, first_party);
        if let Some((command, args)) = &s.stdio {
            if let Some(why) = unpinned_launcher(command, args) {
                out.push(format!("  ! {}: unpinned launcher: {why}", s.name));
            }
            let wrapped = sandbox
                .is_some_and(|p| p.mode != Mode::Off && !p.skip.iter().any(|n| n == &s.name))
                && matches!(backend, Availability::Usable { .. });
            if tier != Tier::FirstParty && !wrapped {
                out.push(format!(
                    "  ! {}: {} stdio server runs with no sandbox here (`[sandbox] mode`, \
                     bubblewrap on Linux); `tole plugin add` and `approve` refuse such a server",
                    s.name,
                    tier.as_str()
                ));
            }
        }
    }
    for (name, e) in lock {
        if e.revoked {
            continue;
        }
        let tier = tier_of(name, Some(e), first_party);
        let n = e.secrets.len();
        if (tier != Tier::FirstParty && n > 0) || n > BROAD_GRANT {
            out.push(format!(
                "  ! {name}: broad grant: {} server holds {n} secret(s) ({}); narrow the \
                 `[secrets]` release and approve it again",
                tier.as_str(),
                e.secrets.join(", ")
            ));
        }
    }
    out
}
