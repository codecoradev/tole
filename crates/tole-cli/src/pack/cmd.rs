//! The `tole pack` command line: `apply` and `list`.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use anyhow::{anyhow, bail};
use clap::Subcommand;

use super::plan::Env;
use super::schema::Pack;

/// `tole pack <action>`.
#[derive(Subcommand, Debug)]
pub enum PackAction {
    /// Apply a template pack (one TOML file, or a built-in `--example`): shows
    /// the plan, asks, then creates what is missing and opens what exists. The
    /// profile and its persona are written, every job is saved PAUSED, a pack
    /// skill is written UNAPPROVED, and no `allow` is set. Run `tole cron
    /// resume ID` to enable a job. Owner only; `--dry-run` writes nothing.
    Apply {
        /// The pack file (at most 64 KiB, not a symlink).
        #[arg(required_unless_present = "example", conflicts_with = "example")]
        file: Option<PathBuf>,
        /// Apply a built-in example pack instead of a file (see `pack list`).
        #[arg(long)]
        example: Option<String>,
        /// The jobs' working directory [default: the current directory].
        #[arg(long)]
        workdir: Option<PathBuf>,
        /// Show the plan and change nothing.
        #[arg(long)]
        dry_run: bool,
        /// Do not ask for confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// The built-in example packs and how much of each is applied.
    List,
}

/// Runs a `tole pack` action. `profile` is the global `--profile`, which does
/// not apply here: a pack names its own profile.
pub fn cli(action: PackAction, profile: Option<&str>) -> anyhow::Result<()> {
    if profile.is_some() {
        bail!("--profile does not apply to `tole pack` (a pack names its own profile)");
    }
    match action {
        PackAction::List => list(),
        PackAction::Apply {
            file,
            example,
            workdir,
            dry_run,
            yes,
        } => {
            // First, before the pack is even read: an owner decision. A dry run
            // too: it reads any path and a parse message can quote its text.
            crate::owner_only::refuse_under_session("tole pack apply")
                .map_err(anyhow::Error::msg)?;
            let text = match (&file, &example) {
                (_, Some(n)) => super::seeds::find(n)?.text.to_string(),
                (Some(f), None) => super::files::read_pack(f)?,
                (None, None) => bail!("give a pack FILE or --example NAME"),
            };
            let pack = Pack::parse(&text).map_err(|e| anyhow!("{e}"))?;
            let plan = super::plan::plan(pack, Env::real(workdir.as_deref())?)?;
            print!("{}", super::show::render(&plan));
            if dry_run {
                println!("\ndry run: nothing was changed");
                return Ok(());
            }
            if plan.creates() && !yes && !confirm("\nApply this pack? [y/N] ") {
                bail!("not applied");
            }
            let mut out = std::io::stdout();
            super::apply::execute(&plan, crate::cron::now(), &mut out)
        }
    }
}

fn confirm(question: &str) -> bool {
    print!("{question}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    // No answer (a closed stdin) is a no.
    let _ = std::io::stdin().lock().read_line(&mut line);
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn list() -> anyhow::Result<()> {
    let env = Env::real(None)?;
    for e in super::seeds::EXAMPLES {
        let pack = Pack::parse(e.text).map_err(|m| anyhow!("built-in pack {}: {m}", e.name))?;
        println!(
            "{}  {}  [{}]",
            e.name,
            pack.title,
            super::plan::applied(&pack, &env)
        );
    }
    // Packs applied from a file: told apart by the `pack:<key>/<job>` job name.
    let l = crate::cron::store::open_read(&env.cron)?;
    let mut others = std::collections::BTreeMap::<String, usize>::new();
    for j in l.state().jobs().filter(|j| !j.job.removed) {
        // Only a job the CLI saved counts (an agent can set a name), and only a
        // well-formed key is printed.
        let name = crate::cron::field(&j.job, "name").and_then(|n| n.strip_prefix("pack:"));
        let key = name.and_then(|n| n.split('/').next()).unwrap_or("");
        let by_cli = crate::cron::field(&j.job, "created_by") == Some("cli");
        if by_cli
            && super::schema::valid_key(key)
            && !super::seeds::EXAMPLES.iter().any(|e| e.name == key)
        {
            *others.entry(key.to_string()).or_default() += 1;
        }
    }
    for (key, n) in others {
        println!("{key}  (applied from a file)  [jobs {n}]");
    }
    println!("apply one with: tole pack apply --example NAME (or tole pack apply FILE)");
    Ok(())
}
