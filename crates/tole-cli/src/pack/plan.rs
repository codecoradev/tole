//! The plan of `tole pack apply`: what exists, what would be created, what
//! would be refused. Reading only; nothing here writes.
//!
//! An object is "applied" when it exists AND carries the pack's mark, and an
//! existing object is never changed:
//! - profile: `[profiles.<name>]` is in the USER config and its
//!   `system_prompt_file` is the pack's persona path. The same name with any
//!   other content is a hand-written profile: refused.
//! - job: `pk-<pack>-<job>` is a live (not removed) job of the cron ledger and
//!   its `name` is `pack:<pack>/<job>`. A removed job counts as not applied.
//! - skill and persona: the file is there; other content is "differs".

use std::path::PathBuf;

use anyhow::{anyhow, bail};

use super::files::read_text;
use super::schema::Pack;
use crate::cron::store;

/// Where `apply` reads and writes. Built from the environment in production
/// and from temporary directories by the tests.
#[derive(Debug, Clone)]
pub struct Env {
    /// The user config file.
    pub config: PathBuf,
    /// The tole data dir (the config's directory): `profiles/`, `skills/`.
    pub data: PathBuf,
    /// The cron job store directory.
    pub cron: PathBuf,
    /// The jobs' working directory.
    pub workdir: PathBuf,
}

impl Env {
    /// The real locations; `workdir` is made absolute and symlink-free, and
    /// defaults to the current directory.
    pub fn real(workdir: Option<&std::path::Path>) -> anyhow::Result<Env> {
        let config = crate::config::user_config_path()
            .ok_or_else(|| anyhow!("cannot resolve the user config (set CODECORA_HOME or HOME)"))?;
        let data = tole_core::paths::tole_data_dir()
            .ok_or_else(|| anyhow!("cannot resolve the tole data dir"))?;
        let wd = match workdir {
            Some(w) => w.to_path_buf(),
            None => std::env::current_dir()?,
        };
        let workdir = std::fs::canonicalize(&wd)
            .map_err(|e| anyhow!("workdir {} is not usable: {e}", wd.display()))?;
        Ok(Env {
            config,
            data,
            cron: crate::cron::default_dir()?,
            workdir,
        })
    }

    pub fn persona_path(&self, profile: &str) -> PathBuf {
        self.data.join("profiles").join(format!("{profile}.md"))
    }

    pub fn skill_path(&self, name: &str) -> PathBuf {
        self.data.join("skills").join(name).join("SKILL.md")
    }
}

/// How one object stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Not there: `apply` creates it.
    New,
    /// There with the pack's mark: opened, not touched.
    Existing,
    /// There with the pack's mark but other content: left as is.
    Differs(String),
}

/// What `apply` would do.
#[derive(Debug)]
pub struct Plan {
    pub pack: Pack,
    pub env: Env,
    pub persona: State,
    pub profile: State,
    pub skills: Vec<State>,
    pub jobs: Vec<State>,
}

impl Plan {
    /// Whether applying would create anything (else it only opens what exists).
    pub fn creates(&self) -> bool {
        [&self.persona, &self.profile]
            .into_iter()
            .chain(&self.skills)
            .chain(&self.jobs)
            .any(|s| *s == State::New)
    }
}

fn user_config(env: &Env) -> anyhow::Result<crate::config::Config> {
    let text = super::config_edit::read_user_config(&env.config)?;
    crate::config::parse(&text, &env.config).map_err(|e| anyhow!("{e}"))
}

fn profile_state(pack: &Pack, env: &Env) -> anyhow::Result<State> {
    let name = pack.profile_name();
    let cfg = user_config(env)?;
    let Some(p) = cfg.profiles.as_ref().and_then(|m| m.get(name)) else {
        return Ok(State::New);
    };
    let mine = persona_str(env, name)?;
    if p.system_prompt_file.as_deref() != Some(mine.as_str()) {
        bail!(
            "profile name `{name}` is taken by a hand-written profile in {} (its \
             system_prompt_file is not {mine}); pick another [profile] name",
            env.config.display()
        );
    }
    Ok(if p.memory_room == pack.profile.memory_room {
        State::Existing
    } else {
        State::Differs("memory_room differs from the pack".into())
    })
}

fn persona_str(env: &Env, name: &str) -> anyhow::Result<String> {
    env.persona_path(name)
        .to_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("the persona path is not UTF-8"))
}

fn persona_state(pack: &Pack, env: &Env, profile: &State) -> anyhow::Result<State> {
    let path = env.persona_path(pack.profile_name());
    let cap = crate::profile::MAX_PERSONA_BYTES;
    match read_text(&path, cap)? {
        None => Ok(State::New),
        Some(t) if t == pack.profile.persona => Ok(State::Existing),
        Some(_) if *profile == State::New => bail!(
            "{} exists with other content and no profile uses it yet; move it away or pick \
             another [profile] name",
            path.display()
        ),
        Some(_) => Ok(State::Differs("the file is not the pack's text".into())),
    }
}

fn skill_state(pack: &Pack, env: &Env, i: usize) -> anyhow::Result<State> {
    let s = &pack.skill[i];
    let path = env.skill_path(&s.name);
    // A job pins the skill its workdir resolves first: a project skill of the
    // same name would silently replace the pack's text.
    if let Some(found) = tole_core::skills::skill_file(Some(&env.workdir), &s.name) {
        if found != path && std::fs::canonicalize(&found).ok() != std::fs::canonicalize(&path).ok()
        {
            bail!(
                "skill `{}` is also at {}: a job started in {} would use that one; \
                 use another --workdir or rename the pack's skill",
                s.name,
                found.display(),
                env.workdir.display()
            );
        }
    }
    match read_text(&path, tole_core::skills::MAX_SKILL_FILE_BYTES)? {
        None => Ok(State::New),
        Some(t) if t == s.body => Ok(State::Existing),
        Some(_) => Ok(State::Differs("the file is not the pack's text".into())),
    }
}

fn job_state(pack: &Pack, env: &Env, i: usize) -> anyhow::Result<State> {
    let j = &pack.job[i];
    let id = pack.job_id(j);
    let l = store::open_read(&env.cron)?;
    let Some(live) = l.state().job(&id).filter(|s| !s.job.removed) else {
        return Ok(State::New);
    };
    let field = |k| crate::cron::field(&live.job, k);
    if field("name") != Some(pack.job_name(j).as_str()) {
        bail!(
            "job id `{id}` exists and is not from this pack (its name is {:?}); remove it \
             first or rename the pack key",
            field("name").unwrap_or("")
        );
    }
    let same = live.job.schedule == j.schedule
        && live.job.timezone == j.timezone
        && field("prompt") == Some(j.prompt.as_str());
    Ok(if same {
        State::Existing
    } else {
        State::Differs("schedule, time zone or prompt differs from the pack".into())
    })
}

/// Reads the machine and decides every object's state. `Err` is a refusal:
/// nothing may be changed.
pub fn plan(pack: Pack, env: Env) -> anyhow::Result<Plan> {
    if !env.workdir.is_absolute() || !env.workdir.is_dir() {
        bail!(
            "workdir `{}` must be an existing absolute directory",
            env.workdir.display()
        );
    }
    let profile = profile_state(&pack, &env)?;
    if profile == State::New {
        // Refused here, before any file is written, when the table would not
        // load (secret-like name, over 64 KiB, a config written another way).
        let persona = persona_str(&env, pack.profile_name())?;
        let room = pack.profile.memory_room.as_deref();
        super::config_edit::prepared(&env.config, &pack.key, pack.profile_name(), &persona, room)?;
    }
    let persona = persona_state(&pack, &env, &profile)?;
    let skills = (0..pack.skill.len())
        .map(|i| skill_state(&pack, &env, i))
        .collect::<anyhow::Result<_>>()?;
    let jobs = (0..pack.job.len())
        .map(|i| job_state(&pack, &env, i))
        .collect::<anyhow::Result<_>>()?;
    Ok(Plan {
        pack,
        env,
        persona,
        profile,
        skills,
        jobs,
    })
}

/// `tole pack list`: how much of `pack` is applied, never an error.
pub fn applied(pack: &Pack, env: &Env) -> String {
    let profile = match profile_state(pack, env) {
        Ok(State::New) => "profile no".to_string(),
        Ok(_) => "profile yes".to_string(),
        Err(_) => "profile name taken by another".to_string(),
    };
    let jobs = (0..pack.job.len())
        .filter(|&i| matches!(job_state(pack, env, i), Ok(s) if s != State::New))
        .count();
    format!("{profile}, jobs {jobs}/{}", pack.job.len())
}
