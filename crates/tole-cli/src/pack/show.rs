//! The text `tole pack apply` shows before it asks: every object with what
//! would happen to it, and the full text of what WOULD BE WRITTEN. Text that
//! will not be written (an object that exists) is not quoted: the plan must
//! not show a persona or a prompt that the run will not use as shown.

use std::fmt::Write;

use super::plan::{Plan, State};

fn word(s: &State) -> String {
    match s {
        State::New => "create".into(),
        State::Existing => "exists, opened as is".into(),
        State::Differs(why) => format!("exists, {why}; left as is"),
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::new();
    for line in text.trim_end().lines() {
        let _ = writeln!(out, "      | {line}");
    }
    out
}

/// The whole plan.
pub fn render(plan: &Plan) -> String {
    let (p, env) = (&plan.pack, &plan.env);
    let name = p.profile_name();
    let mut o = format!("pack {}: {}\n\n", p.key, p.title);
    let _ = writeln!(o, "profile `{name}`: {}", word(&plan.profile));
    let _ = writeln!(o, "  config:  {}", env.config.display());
    if let Some(held) = &plan.adopted {
        let _ = writeln!(o, "  existing profile holds: {held}");
    } else if let Some(r) = &p.profile.memory_room {
        let _ = writeln!(o, "  memory room: {r}");
    }
    let persona = env.persona_path(name).display().to_string();
    let _ = writeln!(o, "  persona file: {persona} ({})", word(&plan.persona));
    if plan.persona == State::New {
        o.push_str(&quoted(&p.profile.persona));
    }
    if let Some(t) = &p.profile.model_tier {
        let _ = writeln!(
            o,
            "  model tier hint: {t}. No model is written: set [profiles.{name}.models] \
             yourself; jobs run on the router or environment default."
        );
    }
    for (s, st) in p.skill.iter().zip(&plan.skills) {
        let path = env.skill_path(&s.name).display().to_string();
        let _ = writeln!(o, "\nskill `{}`: {} ({path})", s.name, word(st));
        if *st == State::New {
            o.push_str(&quoted(&s.body));
        }
    }
    for ((j, st), kept) in p.job.iter().zip(&plan.jobs).zip(&plan.workdirs) {
        let paused = if kept.is_none() { ", saved PAUSED" } else { "" };
        let _ = writeln!(o, "\njob {}: {}{paused}", p.job_id(j), word(st));
        if let Some(wd) = kept {
            let _ = writeln!(
                o,
                "  keeps its workdir {wd}; this run's --workdir does not apply"
            );
            continue;
        }
        let zone = j.timezone.as_deref().unwrap_or("default zone");
        let _ = writeln!(o, "  schedule: {} ({zone})", j.schedule);
        let _ = writeln!(o, "  workdir: {}", env.workdir.display());
        let lim = |n: Option<u64>| n.map_or("default".into(), |n| n.to_string());
        let _ = writeln!(
            o,
            "  limits: steps {}, minutes {}, tokens {}",
            lim(j.max_steps),
            lim(j.max_minutes),
            lim(j.max_tokens)
        );
        let deliver = if j.deliver.is_empty() {
            "session (default)".to_string()
        } else {
            j.deliver.join(", ")
        };
        let _ = writeln!(o, "  deliver: {deliver}\n  skills: {}", j.skills.join(", "));
        o.push_str("  prompt:\n");
        o.push_str(&quoted(&j.prompt));
    }
    let profile = match plan.profile {
        State::New => "the new profile".to_string(),
        _ => format!("the existing profile `{name}` (checked: it has none of them)"),
    };
    let _ = writeln!(
        o,
        "\nNone of this sets `allow`, grants a secret or approves a skill: {profile} is read-only \
         for a cron run, every new job starts paused, and a pack skill needs `tole skills \
         approve` before a job that names it runs."
    );
    o
}
