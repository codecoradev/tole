//! The text `tole pack apply` shows before it asks: every object with what
//! would happen to it, and the full text of what would be written.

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
    if let Some(r) = &p.profile.memory_room {
        let _ = writeln!(o, "  memory room: {r}");
    }
    let _ = writeln!(
        o,
        "  persona file: {} ({})",
        env.persona_path(name).display(),
        word(&plan.persona)
    );
    o.push_str(&quoted(&p.profile.persona));
    if let Some(t) = &p.profile.model_tier {
        let _ = writeln!(
            o,
            "  model tier hint: {t}. No model is written: set [profiles.{name}.models] \
             yourself; jobs run on the router or environment default."
        );
    }
    for (s, st) in p.skill.iter().zip(&plan.skills) {
        let _ = writeln!(
            o,
            "\nskill `{}`: {} ({})",
            s.name,
            word(st),
            env.skill_path(&s.name).display()
        );
        o.push_str(&quoted(&s.body));
    }
    for (j, st) in p.job.iter().zip(&plan.jobs) {
        let _ = writeln!(o, "\njob {}: {}, saved PAUSED", p.job_id(j), word(st));
        let _ = writeln!(
            o,
            "  schedule: {} ({})",
            j.schedule,
            j.timezone.as_deref().unwrap_or("default zone")
        );
        let _ = writeln!(o, "  workdir: {}", env.workdir.display());
        let _ = writeln!(
            o,
            "  limits: steps {}, minutes {}, tokens {}",
            j.max_steps.map_or("default".into(), |n| n.to_string()),
            j.max_minutes.map_or("default".into(), |n| n.to_string()),
            j.max_tokens.map_or("default".into(), |n| n.to_string())
        );
        let deliver = if j.deliver.is_empty() {
            "session (default)".to_string()
        } else {
            j.deliver.join(", ")
        };
        let _ = writeln!(o, "  deliver: {deliver}");
        let _ = writeln!(o, "  skills: {}", j.skills.join(", "));
        o.push_str("  prompt:\n");
        o.push_str(&quoted(&j.prompt));
    }
    o.push_str(
        "\nNothing here sets `allow`, grants a secret or approves a skill: the profile is \
         read-only for a cron run, every job starts paused, and a pack skill needs \
         `tole skills approve` before a job that names it runs.\n",
    );
    o
}
