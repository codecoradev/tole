//! `tole discuss` (#588, owner-only entry point, option (a) of
//! `docs/automation-design.md` "Entry point"): the owner starts, resumes and
//! reads multi-round discussions from a shell.
//!
//! The contract is typed by the owner: question, acceptance criteria,
//! participants, token budget and `max_rounds` are command-line values, never
//! model output. A discussion started here is at depth 0, its participants
//! are read-only inline voices (no tools, no process), and its budget is the
//! one the owner named. Only when the owner passes `--tool` (#1039) are the
//! participants read-only independent children instead, holding exactly the
//! connected tools the owner named, each asked once per discussion
//! ([`helper_tools`]). Nothing here writes a file in the workspace or widens a
//! secret, allow pattern or profile: the host library
//! ([`crate::discussion_host`]) does the work and only the gate decides.

pub mod audit;
mod docs;
pub mod files;
pub mod helper_tools;
pub mod host;
pub mod note;
pub mod owner;
mod plan_text;
pub mod table;
pub mod tool;
mod voices;
pub mod web;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tole_core::advisor::Budget;
use tole_core::discussion::{self, Background, Contract, Gate};
use tole_core::discussion_log::{describe, DiscussionLog};
use tole_core::secrets::SecretSet;

pub use plan_text::{advice, advice_with, cost_plan, cost_plan_with};
pub use table::{show_with, OutcomeTemplate};

use crate::config::Config;
use crate::discussion_host::{Driver, Factory, Outcome};

/// What the owner typed for a new discussion.
#[derive(Debug, Clone, Default)]
pub struct StartArgs {
    /// `None`: a fresh id from the clock.
    pub id: Option<String>,
    pub question: String,
    pub criteria: Vec<String>,
    pub participants: Vec<String>,
    pub budget_tokens: u64,
    pub max_rounds: Option<u32>,
    /// Background files (#1038): paths as the owner typed them, inside the
    /// working folder ([`Env::workdir`]).
    pub files: Vec<String>,
    /// The connected tools the owner allows the helpers (#1039), as registry
    /// names (`mcp_<server>_<tool>`, from `--tool <server>.<tool>` by
    /// [`helper_tools::resolve`]). Empty: inline voices with no tools, as ever.
    pub tools: Vec<String>,
    /// The parallel engine (#902): a round's participants are asked at once.
    pub parallel: bool,
    /// Web searches each participant may make (#902); 0: none.
    pub web_searches: u32,
}

/// Where and with what a discussion runs.
pub struct Env<'a> {
    /// The ledger directory (`$CODECORA_HOME/tole/discussions`).
    pub dir: &'a Path,
    pub cfg: &'a Config,
    /// Profile persona roots: the user config's directory and `$HOME`.
    pub paths: (Option<&'a Path>, Option<&'a Path>),
    pub secrets: SecretSet,
    pub make: Factory,
    /// The working folder background files are named against and read from.
    pub workdir: &'a Path,
    /// The host that starts helper children, for a discussion that allows
    /// tools (#1039); `None` refuses such a discussion.
    pub delegator: Option<Arc<crate::delegate::Delegator>>,
    /// The owner's search backend, for a discussion that allows web searches
    /// (#902); `None` refuses such a discussion.
    pub web: Option<web::Web>,
}

/// A fresh discussion id from the clock (`d-<unix seconds>`).
pub fn fresh_id(now: u64) -> String {
    format!("d-{now}")
}

/// The validated contract for `args`. Background files are named against
/// `workdir`: each is confined to it and read once here, so a refused file
/// (outside it, a symlink, a FIFO, over the size cap) fails before anything
/// starts; the contract keeps only the names and digests.
pub fn contract(
    args: &StartArgs,
    workdir: &Path,
    now: u64,
    secrets: &SecretSet,
) -> Result<Contract, String> {
    contract_and_background(args, workdir, now, secrets).map(|(c, _)| c)
}

/// [`contract`] and the files it read, as the voices will see them: ONE read
/// of each file serves the digest in the contract, the estimate and the first
/// run, so an edit in between cannot leave a ledger that can never resume.
fn contract_and_background(
    args: &StartArgs,
    workdir: &Path,
    now: u64,
    secrets: &SecretSet,
) -> Result<(Contract, Vec<Background>), String> {
    let id = args.id.clone().unwrap_or_else(|| fresh_id(now));
    let c = Contract::new(
        &id,
        &args.question,
        &args.criteria,
        &args.participants,
        args.budget_tokens,
        args.max_rounds,
        secrets,
    )?;
    let c = c
        .with_tools(&args.tools)?
        .with_engine(args.parallel, args.web_searches)?;
    if args.files.is_empty() {
        return Ok((c, Vec::new()));
    }
    // The count and the duplicates first: nothing is read, hashed or
    // sanitized for a list that is refused anyway, and a per-file error
    // cannot hide them.
    if args.files.len() > discussion::MAX_BACKGROUND_FILES {
        return Err(format!(
            "{} background files: at most {} are accepted",
            args.files.len(),
            discussion::MAX_BACKGROUND_FILES
        ));
    }
    let names = files::relative(workdir, &args.files)?;
    if let Some(dup) = names
        .iter()
        .enumerate()
        .find_map(|(i, n)| names[..i].contains(n).then_some(n))
    {
        return Err(format!("background file {dup:?} is listed twice"));
    }
    // Read once now: a refused file fails here, and the contract records the
    // names with the digests of the bytes it saw.
    let read = files::load(workdir, &names, secrets)?;
    let digests: Vec<String> = read.iter().map(|b| b.sha256.clone()).collect();
    Ok((c.with_files(&names, &digests)?, read))
}

/// The contract for `args` and the background files it names, as the voices
/// will read them.
fn prepared(
    args: &StartArgs,
    workdir: &Path,
    now: u64,
    secrets: &SecretSet,
) -> Result<(Contract, Vec<Background>), String> {
    contract_and_background(args, workdir, now, secrets)
}

/// [`advice`] for what the owner typed, for the terminal before a start or
/// a dry run; empty when the contract is invalid (the start reports that).
pub fn advice_for(args: &StartArgs, workdir: &Path, secrets: &SecretSet) -> Vec<String> {
    prepared(args, workdir, now_secs(), secrets)
        .map(|(c, bg)| advice_with(&c, &bg))
        .unwrap_or_default()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Dry run: validates the contract and its participants against the config
/// and returns the cost plan. Writes nothing and calls no provider.
pub fn plan(args: &StartArgs, env: &Env<'_>) -> Result<String, String> {
    let (c, bg) = prepared(args, env.workdir, now_secs(), &env.secrets)?;
    let log = DiscussionLog::at(env.dir, &c.id)?;
    check_participants(&c, env, log)?;
    if !c.tools.is_empty() {
        helper_tools::need_approvals(env.cfg)?;
        helper_tools::tools_reach(&c.participants, &c.tools, env.cfg)?;
    }
    web::need(&c, env.web.as_ref())?;
    Ok(format!("{}\n", cost_plan_with(&c, &bg)))
}

/// [`plan`] for a client that draws its own screen: the same dry run (the
/// contract, its participants and background files are validated, nothing is
/// written, no provider is called) as numbers next to the text. The cost plan
/// is redacted like every other text the owner reads.
pub fn estimate(args: &StartArgs, env: &Env<'_>) -> Result<serde_json::Value, String> {
    let (c, bg) = prepared(args, env.workdir, now_secs(), &env.secrets)?;
    check_participants(&c, env, DiscussionLog::at(env.dir, &c.id)?)?;
    Ok(env.secrets.redact_value(&serde_json::json!({
        "plan": cost_plan_with(&c, &bg),
        "advice": advice_with(&c, &bg),
        "participants": c.participants,
        "max_rounds": c.max_rounds,
        "max_calls": web::max_calls(&c),
        "budget_tokens": c.budget_tokens,
        "round_floor_tokens": host::round_floor_with(&c, &bg),
        "files": c.files,
    })))
}

fn check_participants(c: &Contract, env: &Env<'_>, log: DiscussionLog) -> Result<(), String> {
    Driver::from_config(
        env.cfg,
        env.paths,
        &c.participants,
        log,
        env.secrets.clone(),
        Arc::clone(&env.make),
        Arc::new(Budget::new(c.budget_tokens)),
    )
    .map(|_| ())
}

/// A discussion that is recorded and ready to run: what [`begin`] and
/// [`prepare_resume`] hand to whoever drives it (the terminal blocks on it,
/// `tole serve` runs it on a thread).
pub struct Ready {
    pub driver: Driver,
    pub id: String,
    /// The cost plan shown to the owner before it ran.
    pub plan: String,
    /// What the owner should know before it spends anything ([`advice_with`]).
    pub advice: Vec<String>,
}

/// Validates the owner's contract and records it, without running a round.
/// Everything that can be refused is refused here, before anything is spent;
/// `tole discuss start` and the serve route both go through this one path.
pub fn begin(args: &StartArgs, env: &Env<'_>) -> Result<Ready, String> {
    let (c, bg) = prepared(args, env.workdir, now_secs(), &env.secrets)?;
    let plan = cost_plan_with(&c, &bg);
    let advice = advice_with(&c, &bg);
    let driver = Driver::from_config(
        env.cfg,
        env.paths,
        &c.participants,
        DiscussionLog::at(env.dir, &c.id)?,
        env.secrets.clone(),
        Arc::clone(&env.make),
        Arc::new(Budget::new(c.budget_tokens)),
    )?
    .with_workdir(env.workdir)
    .with_web(env.web.clone())
    .with_background(bg);
    let driver = helper_tools::seat(driver, &c, env.cfg, env.delegator.as_ref())?;
    // Before anything is written: the files the contract was built from are
    // the ones the driver will show, so the ledger can always be resumed.
    driver.check_files(&c)?;
    let id = c.id.clone();
    driver.start(c)?;
    Ok(Ready {
        driver,
        id,
        plan,
        advice,
    })
}

/// Starts a discussion from the owner's contract and runs it to its end.
pub fn start(args: &StartArgs, env: &Env<'_>) -> Result<String, String> {
    let Ready {
        driver, id, plan, ..
    } = begin(args, env)?;
    let out = driver.run().map_err(|e| resumable(&id, &env.secrets, &e))?;
    Ok(format!("{plan}\n\n{}", table::finish_in(&out, &id, env)))
}

/// The driver that continues discussion `id` where its ledger stands.
pub fn prepare_resume(id: &str, env: &Env<'_>) -> Result<Ready, String> {
    let log = DiscussionLog::at(env.dir, id)?;
    let st = log.state()?;
    let c = st
        .contract
        .clone()
        .ok_or_else(|| format!("no discussion `{id}` in {}", env.dir.display()))?;
    // The pot is the discussion's own budget; the ledger counts what was
    // spent and caps every call, so a resumed discussion never gets a fresh
    // allowance.
    let pot = Arc::new(Budget::new(c.budget_tokens));
    let driver = Driver::from_config(
        env.cfg,
        env.paths,
        &c.participants,
        log,
        env.secrets.clone(),
        Arc::clone(&env.make),
        pot,
    )?
    .with_workdir(env.workdir)
    .with_web(env.web.clone());
    // Helpers only when a step can still start one: a stopped or finished
    // discussion is closed or shown without a delegation host (#1039).
    let driver = if helper_tools::needs_helpers(&st.next()) {
        web::need(&c, env.web.as_ref())?;
        helper_tools::seat(driver, &c, env.cfg, env.delegator.as_ref())?
    } else {
        driver
    };
    // A file that is gone or changed is not a failure a resume can cure, so it
    // is reported as it is, without the "continue it with resume" advice.
    driver.check_files(&c)?;
    Ok(Ready {
        driver,
        id: id.to_string(),
        plan: String::new(),
        advice: Vec::new(),
    })
}

/// Continues discussion `id` where its ledger stands (after a crash or a
/// failed call); a finished one just prints its outcome again.
pub fn resume(id: &str, env: &Env<'_>) -> Result<String, String> {
    let ready = prepare_resume(id, env)?;
    let out = ready
        .driver
        .run()
        .map_err(|e| resumable(id, &env.secrets, &e))?;
    Ok(table::finish_in(&out, id, env))
}

fn resumable(id: &str, secrets: &SecretSet, e: &str) -> String {
    format!(
        "{}\nThe discussion is saved: continue it with `tole discuss resume {id}`.",
        secrets.redact(e)
    )
}

/// The outcome as the owner sees it: the host-built text and the cost.
fn finish(out: &Outcome, secrets: &SecretSet) -> String {
    let mut s = format!(
        "{}\nOutcome: {}. Rounds: {}. Tokens used: {}.\n",
        out.text,
        describe(out.gate),
        out.rounds,
        out.tokens_used
    );
    for n in &out.notes {
        s.push_str(&format!("note: {n}\n"));
    }
    if out.gate != Gate::Report {
        s.push_str("This needs the owner: read the escalation above and decide.\n");
    }
    secrets.redact(&s).into_owned()
}

/// The ledger directory, or why there is none.
pub fn dir() -> Result<PathBuf, String> {
    DiscussionLog::default_dir()
        .ok_or_else(|| "cannot resolve the tole data dir (set CODECORA_HOME or HOME)".into())
}

/// Lists the discussions (`id` `None`) or shows one: status, rounds, gate
/// decisions and tokens, never a raw contribution (the audit view).
pub fn show(
    dir: &Path,
    id: Option<&str>,
    as_json: bool,
    secrets: &SecretSet,
) -> Result<String, String> {
    show_with(dir, id, as_json, secrets, OutcomeTemplate::Prose)
}

#[cfg(test)]
#[path = "tests.rs"]
pub(crate) mod tests;
