//! What an agent run of a cron job brings besides its prompt (#579): the
//! job's skills (`--skill`) and its profile (`--profile`, #584).
//!
//! Both are validated when the job is saved, and again when a run is
//! claimed: a skill that is gone or broken, or a profile the user config no
//! longer defines, records the occurrence `blocked` before any token is
//! spent (never a silent run without them).
//!
//! **Pinned content:** an unattended run must follow the instructions the
//! owner chose, not whatever a `git pull` or a cloned repo put there later.
//! Saving a job records a content hash per skill entry (`skill_hashes`,
//! beside `skills`: the #591 package hash for a name entry, the file's
//! bytes hash for a file entry) and per profile skill
//! (`profile_skill_hashes`). A run whose skill no longer matches is
//! `blocked` (`skill_changed`); `tole cron edit --skill` (or `--profile`)
//! re-pins, editing anything else keeps the pins. With
//! skill approval (required by default) a name entry must also be owner-approved
//! (#591), else the run is `blocked` (`skill_not_approved`). The skill text
//! a run uses is parsed from the bytes that were hashed.
//!
//! A profile applies its persona, model, skills and memory room, under the
//! unattended rules:
//! - **Writes:** a run auto-approves a Write only when BOTH the job's
//!   `--allow` and the profile's `allow` cover it (the intersection, never
//!   wider than either). Anything else is parked or refused as before.
//! - **Secrets:** a run receives `Profile::granted(job grants)`. A job has
//!   no grant list, so a profile's `grants` give a cron run nothing: every
//!   secret stays scrubbed from its child processes.
//! - **Model:** the job's `--model` pin, else the profile's default tier,
//!   else the environment's model.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tole_core::ledger::Job;
use tole_core::skills::{Gate, Skill};

use crate::config::Config;
use crate::profile::Profile;

/// A skill entry is a file when it names a path (`/`) or a `.md` file;
/// otherwise it is a skill name, discovered from the job's workdir.
pub fn is_file_entry(entry: &str) -> bool {
    entry.contains('/') || entry.ends_with(".md")
}

/// Largest skill file a cron job reads (bytes).
const MAX_ENTRY_BYTES: u64 = 1024 * 1024;

/// `path`, refused when over [`MAX_ENTRY_BYTES`] without reading it whole.
fn read_small(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_ENTRY_BYTES {
        return Err(format!(
            "not a regular file of at most {MAX_ENTRY_BYTES} bytes"
        ));
    }
    let mut buf = Vec::new();
    file.take(MAX_ENTRY_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > MAX_ENTRY_BYTES {
        return Err(format!("over {MAX_ENTRY_BYTES} bytes"));
    }
    Ok(buf)
}

/// Read one `--skill` entry as it is now: the skill and the hash of the
/// bytes it was parsed from. A file entry (its directory names the skill)
/// hashes the file; a name entry (found from `workdir`, project then
/// user-global) hashes its whole package, as #591 approvals do.
pub fn read_entry(entry: &str, workdir: &Path) -> Result<(Skill, String), String> {
    if is_file_entry(entry) {
        let path = Path::new(entry);
        let bytes = read_small(path).map_err(|e| format!("{entry}: {e}"))?;
        let name = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("skill");
        let text = std::str::from_utf8(&bytes).map_err(|_| format!("{entry}: not UTF-8"))?;
        let skill =
            tole_core::skills::parse_loaded(text, name).map_err(|e| format!("{entry}: {e}"))?;
        Ok((skill, tole_core::skill_index::content_hash(&bytes)))
    } else {
        let pkg = tole_core::skill_approval::read_package(Some(workdir), entry)?;
        let text = std::str::from_utf8(pkg.skill_md())
            .map_err(|_| format!("{entry}: SKILL.md is not UTF-8"))?;
        let skill = tole_core::skills::parse_loaded(text, entry)?;
        Ok((skill, pkg.hash))
    }
}

/// Validate and pin the `--skill` entries of a job being saved: the
/// entries as saved (a file entry made absolute, so the run finds it from
/// any directory) and their content hashes, in the same order.
pub fn pin_skills(
    entries: &[String],
    workdir: &Path,
) -> Result<(Vec<String>, Vec<String>), String> {
    let mut saved = Vec::new();
    let mut hashes = Vec::new();
    for e in entries {
        let e = e.trim();
        let entry = if is_file_entry(e) {
            std::fs::canonicalize(e)
                .map_err(|err| format!("{e}: {err}"))?
                .display()
                .to_string()
        } else {
            e.to_string()
        };
        let (_, hash) = read_entry(&entry, workdir)?;
        saved.push(entry);
        hashes.push(hash);
    }
    Ok((saved, hashes))
}

/// Pin a profile's skills (file paths): path → content hash.
pub fn pin_profile(profile: &Profile, workdir: &Path) -> Result<BTreeMap<String, String>, String> {
    profile
        .skills
        .iter()
        .map(|p| {
            let entry = p.display().to_string();
            let (_, hash) = read_entry(&entry, workdir)?;
            Ok((entry, hash))
        })
        .collect()
}

/// The user config (`None` when there is none).
pub fn user_config() -> Result<Option<Config>, String> {
    user_config_at(crate::config::user_config_path().as_deref())
}

/// [`user_config`] for a given path. Only a plainly absent file is none: one
/// that cannot be inspected is an error (#864) with the path on one line and
/// the ways out, as everywhere else.
fn user_config_at(path: Option<&Path>) -> Result<Option<Config>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    if !crate::config::user_config_present(path)? {
        return Ok(None);
    }
    crate::config::load(path)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// Resolve profile `name` from the user config, the way `--profile` does.
pub fn resolve_profile(name: &str) -> Result<Profile, String> {
    let cfg = user_config()?.unwrap_or_default();
    let base = crate::config::user_config_path().and_then(|p| p.parent().map(Path::to_path_buf));
    let home = std::env::var_os("HOME").map(PathBuf::from);
    Profile::resolve(&cfg, name, base.as_deref(), home.as_deref())
}

/// Everything an agent run needs from the job's skills and profile.
#[derive(Debug, Clone, Default)]
pub struct AgentSetup {
    pub profile: Option<Profile>,
    /// The job's skills, then the profile's.
    pub skills: Vec<Skill>,
}

/// Resolve a job's skills and profile for a run, under the session's
/// approval setting (`TOLE_SKILL_APPROVAL`). The error is the `blocked`
/// reason code and its detail.
pub fn resolve(job: &Job) -> Result<AgentSetup, (&'static str, String)> {
    let (gate, notes) =
        crate::skill_approve::gate_from_env().map_err(|e| ("skill_not_approved", e))?;
    resolve_with(job, &gate).map_err(|e| with_ledger_fault(e, &notes))
}

/// A skill ledger that fails its checkpoint (#879) blocks every approval, so
/// the job is `skill_not_approved`; the `ERROR:` gate note names the real
/// cause and goes into the recorded detail (the run log, never stderr).
fn with_ledger_fault(
    (code, detail): (&'static str, String),
    notes: &[String],
) -> (&'static str, String) {
    match notes.iter().find(|n| n.starts_with("ERROR: ")) {
        Some(n) if code == "skill_not_approved" => (code, format!("{detail}; {n}")),
        _ => (code, detail),
    }
}

/// [`resolve`] with an explicit approval gate.
pub fn resolve_with(job: &Job, gate: &Gate) -> Result<AgentSetup, (&'static str, String)> {
    let workdir = PathBuf::from(super::field(job, "workdir").unwrap_or_default());
    let profile = match super::field(job, "profile") {
        Some(name) => Some(resolve_profile(name).map_err(|e| ("profile_missing", e))?),
        None => None,
    };
    let changed = |entry: &str, pinned: &str, now: &str| {
        (
            "skill_changed",
            format!(
                "skill {entry} changed since the job was saved (pinned {pinned}, now {now}); \
                 review it, then re-pin with `tole cron edit <job> --skill …` (or --profile)"
            ),
        )
    };
    let entries = list(job, "skills");
    let pins = list(job, "skill_hashes");
    if pins.len() != entries.len() {
        return Err((
            "skill_changed",
            "the job's skills are not pinned; re-save them with `tole cron edit <job> --skill …`"
                .into(),
        ));
    }
    let mut skills = Vec::new();
    for (entry, pinned) in entries.iter().zip(&pins) {
        let (skill, hash) = read_entry(entry, &workdir).map_err(|e| ("skill_missing", e))?;
        if &hash != pinned {
            return Err(changed(entry, pinned, &hash));
        }
        if let Gate::Approved(approvals) = gate {
            if !is_file_entry(entry) && !approvals.is_approved(entry, &hash) {
                return Err((
                    "skill_not_approved",
                    format!(
                        "skill {entry} ({hash}) is not approved (skill approval is required); \
                         review it with `tole skills list`, then run \
                         `tole skills approve {entry} --hash {hash}`"
                    ),
                ));
            }
        }
        skills.push(skill);
    }
    let profile_pins: BTreeMap<String, String> = job
        .extra
        .get("profile_skill_hashes")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    for path in profile.iter().flat_map(|p| p.skills.iter()) {
        let entry = path.display().to_string();
        let (skill, hash) = read_entry(&entry, &workdir).map_err(|e| ("skill_missing", e))?;
        match profile_pins.get(&entry) {
            Some(pinned) if *pinned == hash => skills.push(skill),
            Some(pinned) => return Err(changed(&entry, pinned, &hash)),
            None => {
                return Err(changed(
                    &entry,
                    "nothing (not in the profile when saved)",
                    &hash,
                ))
            }
        }
    }
    Ok(AgentSetup { profile, skills })
}

/// A string-list field of a job (empty when absent).
pub fn list(job: &Job, key: &str) -> Vec<String> {
    job.extra
        .get(key)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

impl AgentSetup {
    /// The run's system prompt: the profile's persona, then one section
    /// per skill. `None` when there is neither (the run is unchanged).
    pub fn system_prompt(&self) -> Option<String> {
        let mut out = self
            .profile
            .as_ref()
            .and_then(|p| p.system_prompt.clone())
            .unwrap_or_default();
        for s in &self.skills {
            out.push_str(&format!("\n\n# Skill: {}\n{}", s.name, s.body));
        }
        let out = out.trim_start().to_string();
        (!out.is_empty()).then_some(out)
    }

    /// The model of the run: the job's pin, else the profile's.
    pub fn model(&self, job: &Job) -> Option<String> {
        super::field(job, "model")
            .map(str::to_string)
            .or_else(|| self.profile.as_ref().and_then(|p| p.model.clone()))
    }

    /// The secret names the run may receive: the profile's grants that the
    /// job grants too. A job grants none, so this is always empty today.
    pub fn granted(&self) -> Vec<String> {
        let job_grants: [String; 0] = [];
        self.profile
            .as_ref()
            .map(|p| p.granted(&job_grants))
            .unwrap_or_default()
    }

    /// The memory loop of the run: only for a profiled job while memory is
    /// on (`TOLE_MEMORY=uteke` and the binary present), in the profile's
    /// room.
    pub fn memory(&self, workdir: &Path) -> Option<tole_core::memory::MemoryConfig> {
        let profile = self.profile.as_ref()?;
        let on = std::env::var("TOLE_MEMORY").is_ok_and(|v| v.trim() == "uteke")
            && crate::tool_roster::binary_available("uteke");
        on.then(|| {
            let mut m = tole_core::memory::MemoryConfig::for_cwd("uteke", workdir);
            m.room = tole_core::memory::sanitize_namespace(&profile.memory_room);
            m
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/cron_setup_tests.rs"]
mod tests;
