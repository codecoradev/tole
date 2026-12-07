//! The pack file (#1394): one TOML file, parsed into closed structs.
//!
//! Every struct is `deny_unknown_fields`, so a key the schema does not name is
//! an error, not ignored. The schema has no `allow`, no `grants`, no skill file
//! paths, no `workdir`, no `script`, no `created_by` / `enabled_by` / `paused`,
//! no model names, no hooks and no `watch`: a pack cannot widen what a job may
//! do, cannot enable itself and cannot run a command. See `docs/threat-model.md`
//! ("Template packs").

use serde::Deserialize;

/// The pack file format this build reads.
pub const FORMAT: u32 = 1;
/// Largest pack file (bytes), read with `read_plain_file`.
pub const MAX_PACK_BYTES: u64 = 64 * 1024;
const MAX_PERSONA: usize = 32 * 1024;
const MAX_PROMPT: usize = 8 * 1024;
const MAX_ITEMS: usize = 8;
/// A pack key or a job key.
const MAX_KEY: usize = 24;
const MAX_SKILL_NAME: usize = 48;

/// A template pack: a profile, optional skills (text) and cron jobs.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    /// The format version (`1`).
    pub pack: u32,
    /// The stable key: `[a-z0-9-]`, at most 24 characters.
    pub key: String,
    pub title: String,
    pub profile: ProfileSpec,
    #[serde(default)]
    pub skill: Vec<SkillSpec>,
    pub job: Vec<JobSpec>,
}

/// The profile a pack writes: a persona file and a table with two keys.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSpec {
    /// Default: the pack key.
    pub name: Option<String>,
    pub persona: String,
    pub memory_room: Option<String>,
    /// `light | standard | heavy`: a hint printed by `apply`, never written.
    pub model_tier: Option<String>,
}

/// A skill as text: written unapproved, never approved by a pack.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillSpec {
    pub name: String,
    pub body: String,
}

/// An agent job, saved paused.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobSpec {
    /// `[a-z0-9_]`, at most 24 characters (no `-`: the id `pk-<pack>-<job>`
    /// then splits at its last `-`, so two packs cannot share an id).
    pub key: String,
    pub schedule: String,
    pub timezone: Option<String>,
    pub prompt: String,
    /// Names of skills declared in this pack.
    #[serde(default)]
    pub skills: Vec<String>,
    pub max_steps: Option<u64>,
    pub max_minutes: Option<u64>,
    pub max_tokens: Option<u64>,
    /// Only `log` or `session`.
    #[serde(default)]
    pub deliver: Vec<String>,
}

fn key_ok(s: &str, max: usize, extra: u8) -> bool {
    let b = s.as_bytes();
    (1..=max).contains(&b.len())
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == extra)
        && b[0].is_ascii_alphanumeric()
}

/// A character the owner cannot see in the plan but a model reads: a control
/// character (newline and tab aside), everything `skills::draft::is_hidden`
/// knows (zero-width, bidi, tag block, variation selectors, fillers, soft
/// hyphen), the rest of the categories Cf (format: a zero-width joiner is one,
/// so a joined emoji is refused), Co (private use), Zl and Zp, and an
/// approximation of Cn (no Unicode tables, no new dependency): the
/// noncharacters and the planes with no assigned characters.
fn hidden(c: char) -> bool {
    c != '\n'
        && c != '\t'
        && (c.is_control() || tole_core::skill_draft::is_hidden(c) || is_format_or_empty(c as u32))
}

/// Cf, Co, Zl, Zp and the approximated Cn, by code point.
fn is_format_or_empty(u: u32) -> bool {
    matches!(u, 0x600..=0x605 | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0x2028..=0x2029)
        || matches!(u, 0x34F | 0x17B4..=0x17B5 | 0x180B..=0x180D | 0x180F | 0x2065 | 0xFFF0..=0xFFF8)
        || matches!(u, 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3)
        || matches!(u, 0x1D173..=0x1D17A | 0xE000..=0xF8FF | 0xFDD0..=0xFDEF | 0xFFF9..=0xFFFB)
        || matches!(u, 0x40000..=0xDFFFF | 0xE0080..=0xE00FF | 0xE01F0..=0x10FFFF)
        || u & 0xFFFE == 0xFFFE
}

/// Text that is shown on a terminal and written to a file: not empty, capped,
/// and with no [`hidden`] character. Refused, never stripped, so the file
/// holds what the owner read.
fn text_ok(label: &str, s: &str, max: usize) -> Result<(), String> {
    if s.trim().is_empty() {
        return Err(format!("{label} is empty"));
    }
    if s.len() > max {
        return Err(format!("{label} is larger than {} KiB", max / 1024));
    }
    if let Some(c) = s.chars().find(|&c| hidden(c)) {
        return Err(format!(
            "{label} holds a control or hidden character (U+{:04X}); a pack's text must be \
             what the plan shows",
            c as u32
        ));
    }
    Ok(())
}

/// Whether `room` is exactly this profile's own default room, `profile-<name>`.
/// No suffix form: profile names may hold `-`, so `profile-a-b` would be the
/// default room of another profile `a-b`.
pub fn own_room(name: &str, room: &str) -> bool {
    room == format!("profile-{name}")
}

/// `s` made safe to print in an error: hidden, control and newline characters
/// become `?`, and it is cut to 80 characters (a pack is untrusted).
fn safe(s: &str) -> String {
    let cut = s
        .chars()
        .take(80)
        .map(|c| if hidden(c) || c == '\n' { '?' } else { c });
    cut.collect()
}

/// A pack key (`pack list` prints only keys that pass).
pub fn valid_key(s: &str) -> bool {
    key_ok(s, MAX_KEY, b'-') && !s.ends_with('-')
}

impl Pack {
    /// Parses and validates pack text. Nothing is read from the machine here.
    pub fn parse(text: &str) -> Result<Pack, String> {
        let pack: Pack = toml::from_str(text).map_err(|e| {
            // The line and the message, no excerpt of the file. The message can
            // still name a key or a value, so it is cut and made terminal-safe.
            let line = e.span().map_or(1, |s| {
                text[..s.start.min(text.len())].matches('\n').count() + 1
            });
            let msg: String = (e.message().chars().take(200))
                .map(|c| if hidden(c) || c == '\n' { '?' } else { c })
                .collect();
            format!("not a valid pack (near line {line}): {msg}")
        })?;
        pack.validate()?;
        Ok(pack)
    }

    /// The profile name: `[profile] name`, else the pack key.
    pub fn profile_name(&self) -> &str {
        self.profile.name.as_deref().unwrap_or(&self.key)
    }

    /// The job id, `pk-<packkey>-<jobkey>`.
    pub fn job_id(&self, job: &JobSpec) -> String {
        format!("pk-{}-{}", self.key, job.key)
    }

    /// The job's `name`, the mark of "this job came from this pack".
    pub fn job_name(&self, job: &JobSpec) -> String {
        format!("pack:{}/{}", self.key, job.key)
    }

    fn validate(&self) -> Result<(), String> {
        if self.pack != FORMAT {
            return Err(format!(
                "pack format {} is not supported (this build reads pack = {FORMAT})",
                self.pack
            ));
        }
        if !valid_key(&self.key) {
            return Err(format!(
                "key {:?} must be 1-{MAX_KEY} of a-z, 0-9 and `-`, not starting or ending with `-`",
                self.key
            ));
        }
        text_ok("title", &self.title, 80)?;
        if self.title.contains('\n') {
            return Err("title must be one line".into());
        }
        let name = self.profile_name();
        if !crate::config::valid_profile_name(name) {
            return Err(format!("profile name {name:?} is not a valid profile name"));
        }
        text_ok("profile.persona", &self.profile.persona, MAX_PERSONA)?;
        if let Some(room) = self.profile.memory_room.as_deref() {
            if !own_room(name, room) {
                return Err(format!(
                    "profile.memory_room must be exactly `profile-{name}` (a pack may not read \
                     another profile's or a repository's memory), got {room:?}"
                ));
            }
        }
        if let Some(t) = self.profile.model_tier.as_deref() {
            if !crate::config::EXEC_TIERS.contains(&t) {
                return Err(format!(
                    "profile.model_tier must be light, standard or heavy, got {t:?}"
                ));
            }
        }
        if self.skill.len() > MAX_ITEMS || self.job.is_empty() || self.job.len() > MAX_ITEMS {
            return Err(format!(
                "a pack has 1-{MAX_ITEMS} jobs and at most {MAX_ITEMS} skills"
            ));
        }
        for (i, s) in self.skill.iter().enumerate() {
            self.check_skill(s, i)?;
        }
        for (i, j) in self.job.iter().enumerate() {
            self.check_job(j, i)?;
        }
        Ok(())
    }

    fn check_skill(&self, s: &SkillSpec, i: usize) -> Result<(), String> {
        let at = format!("skill[{i}]");
        if !key_ok(&s.name, MAX_SKILL_NAME, b'-') {
            return Err(format!(
                "{at}.name must be 1-{MAX_SKILL_NAME} of a-z, 0-9 and `-`"
            ));
        }
        if self.skill[..i].iter().any(|o| o.name == s.name) {
            return Err(format!("{at}: skill `{}` is declared twice", s.name));
        }
        let max = tole_core::skills::MAX_SKILL_CHARS;
        text_ok(&format!("{at}.body"), &s.body, max)?;
        // The frontmatter must name this skill: the loader refuses a mismatch.
        tole_core::skills::parse_skill(&s.body, &s.name)
            .map_err(|e| format!("{at}.body: {}", safe(&e)))?;
        Ok(())
    }

    fn check_job(&self, j: &JobSpec, i: usize) -> Result<(), String> {
        let at = format!("job[{i}]");
        if !key_ok(&j.key, MAX_KEY, b'_') {
            return Err(format!("{at}.key must be 1-{MAX_KEY} of a-z, 0-9 and `_`"));
        }
        if self.job[..i].iter().any(|o| o.key == j.key) {
            return Err(format!("{at}: job key `{}` is used twice", j.key));
        }
        tole_core::cron::Schedule::parse(&j.schedule)
            .map_err(|e| format!("{at}.schedule: {}", safe(&e.to_string())))?;
        if let Some(z) = &j.timezone {
            tole_core::tz::resolve(&*crate::cron::store::zones(), z)
                .map_err(|e| format!("{at}.timezone: {}", safe(&e.to_string())))?;
        }
        text_ok(&format!("{at}.prompt"), &j.prompt, MAX_PROMPT)?;
        for (k, v) in [
            ("max_steps", j.max_steps),
            ("max_minutes", j.max_minutes),
            ("max_tokens", j.max_tokens),
        ] {
            let cap = if k == "max_minutes" {
                crate::cron::agent::MAX_MINUTES
            } else {
                u64::MAX
            };
            if v.is_some_and(|n| n == 0 || n > cap) {
                return Err(format!("{at}.{k} must be 1 to {cap}"));
            }
        }
        if let Some(d) = j
            .deliver
            .iter()
            .find(|d| !matches!(d.as_str(), "log" | "session"))
        {
            return Err(format!("{at}.deliver: only `log` and `session`, got {d:?}"));
        }
        for s in &j.skills {
            if !self.skill.iter().any(|d| &d.name == s) {
                return Err(format!(
                    "{at}.skills: `{}` is not declared by a [[skill]] of this pack",
                    safe(s)
                ));
            }
        }
        Ok(())
    }
}
