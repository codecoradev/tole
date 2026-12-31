//! Dormant profiles (#584, design `profiles-collaboration-secrets.md` A5.1,
//! A6, A9.3): a named `[profiles.<name>]` table in the user config. A
//! profile is configuration and a persona file only. [`Profile::resolve`] is
//! the one way to use it: it reads that profile's persona file and nothing
//! else, and starts nothing (no process, no provider call, no memory read).
//! An unselected profile costs nothing but its config lines.
//!
//! The resolved values enter the existing settings resolution as one layer
//! (`config_apply::Source::Profile`, between the per-key flags and the
//! environment), so every face that consumes `Settings` honors a profile
//! without new plumbing.

use crate::config::{Config, ModelTiers, ProfileConfig};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Size cap of a persona file, like the config file itself.
pub const MAX_PERSONA_BYTES: u64 = 64 * 1024;

/// A selected profile, resolved: what it contributes to a session.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub name: String,
    /// The persona file's text (`None` when the profile names none).
    pub system_prompt: Option<String>,
    /// Pre-authorized tool patterns (empty = the profile adds none).
    pub allow: Vec<String>,
    /// uteke room of the memory loop: `memory_room`, else `profile-<name>`.
    pub memory_room: String,
    /// Skill files to preload.
    pub skills: Vec<PathBuf>,
    /// Secret NAMES the profile may be granted (never values).
    pub grants: Vec<String>,
    /// All tiers, for the router (#586) and the advisor (#587).
    pub models: ModelTiers,
    /// The `default` tier's model, used for the session.
    pub model: Option<String>,
    /// The advisor tier's model (#587): consulted, never executes.
    pub advisor: Option<String>,
    /// `consult_advisor` calls per run (default 3).
    pub advisor_max_uses: u32,
    /// Its serve sessions opt in to the automatic approval reviewer (#995).
    pub approvals_auto: bool,
    /// The connected MCP servers it attaches (`None`: all of them).
    pub mcp_servers: Option<Vec<String>>,
}

impl Profile {
    /// Resolve profile `name` of the (layered) config. `base` is the
    /// directory relative paths are taken from (the user config's), `home`
    /// expands `~/`. Reads only this profile's persona file.
    pub fn resolve(
        cfg: &Config,
        name: &str,
        base: Option<&Path>,
        home: Option<&Path>,
    ) -> Result<Profile, String> {
        let profiles = cfg.profiles.as_ref().filter(|p| !p.is_empty());
        let Some(p) = profiles.and_then(|p| p.get(name)) else {
            return Err(match profiles {
                None => format!(
                    "unknown profile `{name}`: the user config defines no profiles \
                     (add a [profiles.{name}] table)"
                ),
                Some(all) => format!(
                    "unknown profile `{name}` (defined: {})",
                    all.keys().cloned().collect::<Vec<_>>().join(", ")
                ),
            });
        };
        Self::from_config(name, p, base, home)
    }

    fn from_config(
        name: &str,
        p: &ProfileConfig,
        base: Option<&Path>,
        home: Option<&Path>,
    ) -> Result<Profile, String> {
        let at = |key: &str, raw: &str| {
            expand(raw, base, home).ok_or_else(|| {
                format!(
                    "profiles.{name}.{key}: cannot resolve {raw:?} (no home or config directory)"
                )
            })
        };
        let system_prompt = match p.system_prompt_file.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(raw) => {
                let path = at("system_prompt_file", raw)?;
                Some(
                    read_persona(&path)
                        .map_err(|e| format!("profiles.{name}.system_prompt_file: {e}"))?,
                )
            }
        };
        let skills = p
            .skills
            .iter()
            .flatten()
            .map(|s| at("skills", s))
            .collect::<Result<Vec<_>, _>>()?;
        let models = p.models.clone().unwrap_or_default();
        let model = models.tier(models.default_tier()).map(str::to_string);
        Ok(Profile {
            name: name.to_string(),
            system_prompt,
            allow: p.allow.clone().unwrap_or_default(),
            memory_room: p
                .memory_room
                .clone()
                .unwrap_or_else(|| format!("profile-{name}")),
            skills,
            grants: p.grants.clone().unwrap_or_default(),
            advisor: models.advisor.clone().filter(|a| !a.trim().is_empty()),
            advisor_max_uses: p
                .advisor_max_uses
                .unwrap_or(tole_core::advisor::DEFAULT_MAX_USES),
            approvals_auto: p
                .approvals_auto
                .as_ref()
                .is_some_and(|a| a.enabled == Some(true)),
            mcp_servers: p.mcp_servers.clone(),
            models,
            model,
        })
    }

    /// The secrets a run of this profile may receive: the names both the
    /// parent's grant and this profile's grant list (#583 invariant
    /// "child allowlist = parent ∩ profile", applied to secrets). Order
    /// follows the profile; nothing outside the parent's grant ever passes.
    pub fn granted(&self, parent: &[String]) -> Vec<String> {
        self.grants
            .iter()
            .filter(|g| parent.contains(g))
            .cloned()
            .collect()
    }
}

/// `tole doctor` lines for the advisor tier (#587): the profiles that
/// declare one and their per-run cap. Names only, never the model.
pub fn advisor_doctor_lines(cfg: &Config) -> Vec<String> {
    let with: Vec<String> = cfg
        .profiles
        .iter()
        .flatten()
        .filter(|(_, p)| {
            p.models
                .as_ref()
                .and_then(|m| m.advisor.as_deref())
                .is_some_and(|a| !a.trim().is_empty())
        })
        .map(|(name, p)| {
            let n = p
                .advisor_max_uses
                .unwrap_or(tole_core::advisor::DEFAULT_MAX_USES);
            format!("{name} ({n} uses per run)")
        })
        .collect();
    if with.is_empty() {
        return vec!["advisor: off (no profile declares models.advisor)".into()];
    }
    vec![format!(
        "advisor: {} (consult_advisor in missions, delegated children and cron runs)",
        with.join(", ")
    )]
}

/// `tole doctor` line of the profiles `tole serve` can open a session as
/// (#740): `serve profiles: name (room <room>, <n> allow), ...`. Names, rooms
/// and counts only: never persona text, an allow pattern, a model or a secret.
/// `None` when the user config defines no profile. A name that is not a
/// well-formed profile name is shown as `?`, never as written.
pub fn serve_profiles_doctor_line(cfg: &Config) -> Option<String> {
    let all = cfg.profiles.as_ref().filter(|p| !p.is_empty())?;
    let items: Vec<String> = all
        .iter()
        .map(|(name, p)| {
            if !crate::config::valid_profile_name(name) {
                return "?".to_string();
            }
            let room = tole_core::memory::sanitize_namespace(
                &p.memory_room
                    .clone()
                    .unwrap_or_else(|| format!("profile-{name}")),
            );
            let allow = p.allow.as_ref().map_or(0, Vec::len);
            format!("{name} (room {room}, {allow} allow)")
        })
        .collect();
    Some(format!("serve profiles: {}", items.join(", ")))
}

/// `~/x` against `home`, an absolute path as is, anything else against
/// `base`. `None` when the needed directory is unknown.
fn expand(raw: &str, base: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(rest) = raw.strip_prefix("~/") {
        return home.map(|h| h.join(rest));
    }
    let p = Path::new(raw);
    if p.is_absolute() {
        Some(p.to_path_buf())
    } else {
        base.map(|b| b.join(p))
    }
}

fn read_persona(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = Vec::new();
    file.take(MAX_PERSONA_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if buf.len() as u64 > MAX_PERSONA_BYTES {
        return Err(format!(
            "{} is larger than the {} KiB limit",
            path.display(),
            MAX_PERSONA_BYTES / 1024
        ));
    }
    String::from_utf8(buf).map_err(|_| format!("{} is not valid UTF-8", path.display()))
}

#[cfg(test)]
#[path = "../../tests/unit/profile_tests.rs"]
mod tests;
