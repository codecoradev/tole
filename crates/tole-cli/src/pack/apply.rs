//! Executing a plan. NOT transactional: the order is persona file, skill
//! files, the profile block, then the jobs, and each object is checked before
//! it is created, so a run that stopped half way is completed by running the
//! same command again. Nothing that exists is modified.

use std::io::Write;

use anyhow::{anyhow, Context};

use super::plan::{Plan, State};
use crate::cron::CreateSpec;

fn say(out: &mut dyn Write, line: String) -> anyhow::Result<()> {
    writeln!(out, "{line}")?;
    out.flush()?;
    Ok(())
}

/// Creates `path` with `text`. A file that appeared there while the owner read
/// the plan must hold exactly `text` (`Ok(false)`: it is the pack's), or the
/// apply stops: nothing may point at a file the owner did not approve.
fn write_or_verify(path: &std::path::Path, text: &str, what: &str) -> anyhow::Result<bool> {
    if super::files::create_new(path, text)? {
        return Ok(true);
    }
    match super::files::read_text(path, text.len() as u64 + 1)? {
        Some(t) if t == text => Ok(false),
        _ => anyhow::bail!(
            "{what} {} appeared after the plan was shown and does not hold the pack's text; \
             nothing more was written",
            path.display()
        ),
    }
}

/// Applies `plan`, writing one line per object to `out` as it goes.
pub fn execute(plan: &Plan, now: i64, out: &mut dyn Write) -> anyhow::Result<()> {
    let (pack, env) = (&plan.pack, &plan.env);
    let name = pack.profile_name();
    let persona_path = env.persona_path(name);
    let persona_str = persona_path
        .to_str()
        .ok_or_else(|| anyhow!("the persona path is not UTF-8"))?;

    let mut wrote_persona = false;
    if plan.persona == State::New {
        wrote_persona = write_or_verify(&persona_path, &pack.profile.persona, "persona file")?;
    }
    for (s, st) in pack.skill.iter().zip(&plan.skills) {
        let path = env.skill_path(&s.name);
        let line = match st {
            State::New if write_or_verify(&path, &s.body, "skill file")? => {
                let hash = tole_core::skill_approval::read_package(None, &s.name)
                    .map_err(|e| anyhow!("skill {}: {e}", s.name))?
                    .hash;
                format!(
                    "wrote skill {} (not approved; run: tole skills approve {} --hash {hash})",
                    s.name, s.name
                )
            }
            State::Differs(why) => {
                format!("opened existing skill {} ({why})", s.name)
            }
            _ => format!("opened existing skill {}", s.name),
        };
        say(out, line)?;
    }
    let line = match plan.profile {
        State::New => {
            let room = pack.profile.memory_room.as_deref();
            super::config_edit::add_profile(&env.config, &pack.key, name, persona_str, room)?;
            format!(
                "created profile {name} (persona {}, table appended to {})",
                persona_path.display(),
                env.config.display()
            )
        }
        State::Existing if wrote_persona => {
            format!("opened existing profile {name} (wrote its missing persona file)")
        }
        State::Differs(ref why) => format!("opened existing profile {name} ({why})"),
        State::Existing => format!("opened existing profile {name}"),
    };
    say(out, line)?;

    for (j, st) in pack.job.iter().zip(&plan.jobs) {
        let id = pack.job_id(j);
        let line = match st {
            State::New => {
                create_job(plan, j, &id, now)?;
                format!("created job {id} (paused)")
            }
            State::Differs(why) => format!("opened existing job {id} ({why})"),
            State::Existing => format!("opened existing job {id}"),
        };
        say(out, line)?;
    }
    finish(plan, out)
}

fn create_job(plan: &Plan, j: &super::schema::JobSpec, id: &str, now: i64) -> anyhow::Result<()> {
    let (pack, env) = (&plan.pack, &plan.env);
    let spec = CreateSpec {
        id: Some(id.to_string()),
        name: Some(pack.job_name(j)),
        schedule: j.schedule.clone(),
        prompt: Some(j.prompt.clone()),
        workdir: env.workdir.clone(),
        max_steps: j.max_steps,
        max_minutes: j.max_minutes,
        max_tokens: j.max_tokens,
        deliver: j.deliver.clone(),
        skills: j.skills.clone(),
        profile: Some(pack.profile_name().to_string()),
        // A pack never enables a job: only `tole cron resume` does.
        paused: true,
        timezone: j.timezone.clone(),
        ..Default::default()
    };
    crate::cron::create(&env.cron, spec, now).with_context(|| format!("creating job {id}"))?;
    Ok(())
}

/// The closing lines: the model hint and how to enable what is still paused.
fn finish(plan: &Plan, out: &mut dyn Write) -> anyhow::Result<()> {
    let (pack, env) = (&plan.pack, &plan.env);
    if let Some(t) = &pack.profile.model_tier {
        let n = pack.profile_name();
        say(
            out,
            format!("note: model tier hint `{t}`; set [profiles.{n}.models] yourself"),
        )?;
    }
    let l = crate::cron::store::open_read(&env.cron)?;
    let paused: Vec<String> = pack
        .job
        .iter()
        .map(|j| pack.job_id(j))
        .filter(|id| {
            l.state()
                .job(id)
                .is_some_and(|s| !s.job.removed && s.job.paused)
        })
        .collect();
    if !pack.skill.is_empty() {
        say(
            out,
            "note: a job that names a pack skill is blocked (skill_not_approved) until the \
             skill is approved: tole skills approve NAME --hash sha256:... (see tole skills list)"
                .into(),
        )?;
    }
    for id in paused {
        say(out, format!("to enable: tole cron resume {id}"))?;
    }
    Ok(())
}
