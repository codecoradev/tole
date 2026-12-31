//! The identity of a sandbox profile as the plugin lock records it (#750,
//! design `sandbox-design.md` §6.1): its name and a hash of what it grants
//! after path resolution. An approval binds both, so a profile edited in
//! the user config (a wider network, another read or write grant, a path
//! that now resolves elsewhere) is not the one the owner approved.

use sha2::{Digest, Sha256};
use std::path::PathBuf;

use super::{Network, Policy, Profile, Workspace};

/// A profile's name and [`Profile::hash`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileId {
    pub name: String,
    pub hash: String,
}

impl Profile {
    /// `sha256:<hex>` of the effective grants: workspace mode, network and
    /// the extra read and write paths, each path resolved the way a launch
    /// resolves it (symlinks followed as far as the path exists), sorted and
    /// de-duplicated, every field length-prefixed. Pure but for reading the
    /// file system to resolve links. `protect` only narrows a writable
    /// workspace and is not a grant, so it is not part of the hash.
    pub fn hash(&self) -> String {
        let workspace = match self.workspace {
            Workspace::None => "none",
            Workspace::Read => "read",
            Workspace::Write => "write",
        };
        let network = match self.network {
            Network::None => "none",
            Network::Host => "host",
        };
        let resolved = |v: &[PathBuf]| -> Vec<String> {
            let mut out: Vec<String> = v
                .iter()
                .map(|p| {
                    crate::paths::canon_lenient(p)
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            out.sort();
            out.dedup();
            out
        };
        let mut h = Sha256::new();
        h.update(b"tole-sandbox-profile-v1\0");
        let mut field = |bytes: &[u8]| {
            h.update((bytes.len() as u64).to_be_bytes());
            h.update(bytes);
        };
        field(workspace.as_bytes());
        field(network.as_bytes());
        for set in [resolved(&self.read), resolved(&self.write)] {
            field(&(set.len() as u64).to_be_bytes());
            for p in &set {
                field(p.as_bytes());
            }
        }
        let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        format!("sha256:{hex}")
    }
}

impl Policy {
    /// The identity of the profile CONFIGURED for `server`, or `None` when
    /// none applies: the sandbox is off or the owner skips it. It says
    /// nothing about whether a sandbox can actually be applied; approval and
    /// admission use [`Policy::applied_profile`].
    pub fn profile_id(&self, server: &str) -> Option<ProfileId> {
        if self.mode == super::Mode::Off || self.skip.iter().any(|s| s == server) {
            return None;
        }
        let (name, profile) = self.profile_for(server);
        Some(ProfileId {
            name: name.to_string(),
            hash: profile.hash(),
        })
    }
}

impl Policy {
    /// The identity of the profile `server` actually runs under: as
    /// [`Policy::profile_id`], and `None` unless `avail` is a usable backend.
    /// With no working backend a server in mode `optional` runs unwrapped, so
    /// no profile applies to it, and an approval records (and admission
    /// compares) exactly that. The one helper approval, admission, `list`
    /// and `diff` share, so they cannot disagree. (Whether the server is a
    /// stdio one is the caller's to say.)
    pub fn applied_profile(&self, server: &str, avail: &super::Availability) -> Option<ProfileId> {
        matches!(avail, super::Availability::Usable { .. })
            .then(|| self.profile_id(server))
            .flatten()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/sandbox_identity_tests.rs"]
mod tests;
