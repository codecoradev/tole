//! Change-watch jobs (#1392, design `docs/automation-design.md`, "Change
//! watch"): `tole cron create --watch KIND:TARGET`, KIND `file`, `folder` or
//! `command`.
//!
//! A watch job is an ordinary job whose `schedule` is `@every <dur>` (the
//! CHECK interval, 5 minutes to 1 day) and whose host-owned `extra.watch` is
//! `{kind, target, notify_on_no_change}`. On a due tick (`tick` only: `tole
//! cron run` and a webhook fire stay unconditional) the check runs first
//! ([`gate`]) and the job body runs only when the fingerprint changed.
//!
//! The fingerprint of the last settled check is in the ledger, in the `done`
//! of the run: `usage.watch = {changed, baseline, key, fp}` ([`prior`]). It
//! counts only if its fire was claimed after the job version's `at`, so
//! an `edit`, a `resume` or a pause (which reset `at`) re-baseline and never
//! cause a surprise run. The first look is a baseline and never fires. A
//! crash mid-run leaves an `interrupted` done with no fingerprint, so the next
//! tick fires again (at-least-once for a change). A failed check settles an
//! `error` run and leaves the baseline as it was.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tole_core::cancel::CancelToken;
use tole_core::ledger::{Job, LedgerState, RunStatus};

use super::tick::{RunResult, Trigger};
use super::watch_check::{self as check, Observed};
use super::watch_context as context;

/// Shortest and longest check interval (seconds).
pub const MIN_INTERVAL_SECS: i64 = 300;
pub const MAX_INTERVAL_SECS: i64 = 86_400;

/// What is watched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File,
    Folder,
    Command,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Folder => "folder",
            Kind::Command => "command",
        }
    }
}

/// The `watch` field of a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub kind: Kind,
    /// A path inside the workdir (`file`, `folder`) or an argv line (`command`).
    pub target: String,
    /// Settle a tick that found nothing new with a visible line, not silently.
    #[serde(default)]
    pub notify_on_no_change: bool,
}

impl Spec {
    /// `KIND:TARGET`.
    pub fn parse(s: &str) -> Result<Spec, String> {
        let (kind, target) = s.split_once(':').ok_or("expected KIND:TARGET")?;
        let kind = match kind.trim() {
            "file" => Kind::File,
            "folder" => Kind::Folder,
            "command" => Kind::Command,
            other => return Err(format!("unknown kind `{other}` (file, folder or command)")),
        };
        let target = target.trim();
        if target.is_empty() {
            return Err("the target is empty".into());
        }
        Ok(Spec {
            kind,
            target: target.to_string(),
            notify_on_no_change: false,
        })
    }

    /// `kind:target`, as `tole cron list` shows it.
    pub fn label(&self) -> String {
        format!("{}:{}", self.kind.as_str(), self.target)
    }
}

/// The `--watch` and `--notify-on-no-change` flags of `create` and `edit`.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct WatchArgs {
    /// Run the job only when KIND:TARGET changed (KIND is `file`, `folder`
    /// or `command`; a path is inside the workdir, a command is argv, no
    /// shell). SCHEDULE must be `@every <5m..1d>`: the check interval. The
    /// first look is a baseline.
    #[arg(long, value_name = "KIND:TARGET")]
    pub watch: Option<String>,
    /// A check that found no change settles a visible line instead of
    /// staying silent [`--notify-on-no-change=false` turns it off].
    #[arg(long, value_name = "BOOL", num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    pub notify_on_no_change: Option<bool>,
}

impl WatchArgs {
    /// The watch of `old` after an `edit` applies these flags to it.
    pub fn edited(&self, old: &Job) -> anyhow::Result<Option<Spec>> {
        let cur = of(old).map_err(|e| anyhow::anyhow!("{e}; remove and re-create the job"))?;
        self.apply(cur, super::trust::by_owner(old))
            .map_err(|e| anyhow::anyhow!("--watch: {e}"))
    }

    /// The watch of a job a human creates with these flags.
    pub fn created(&self) -> anyhow::Result<Option<Spec>> {
        self.apply(None, true)
            .map_err(|e| anyhow::anyhow!("--watch: {e}"))
    }

    /// The watch a job has after these flags are applied to `current`.
    /// `owner`: the job was saved by its owner (only such a job may watch).
    pub fn apply(&self, current: Option<Spec>, owner: bool) -> Result<Option<Spec>, String> {
        let notify = self.notify_on_no_change;
        match (&self.watch, current) {
            (Some(_), _) if !owner => Err("only a job saved by its owner may watch; remove it \
                 and re-create it with `tole cron create --watch`"
                .into()),
            (Some(s), cur) => {
                let mut new = Spec::parse(s)?;
                new.notify_on_no_change =
                    notify.unwrap_or(cur.is_some_and(|c| c.notify_on_no_change));
                Ok(Some(new))
            }
            (None, Some(mut cur)) => {
                cur.notify_on_no_change = notify.unwrap_or(cur.notify_on_no_change);
                Ok(Some(cur))
            }
            (None, None) if notify.is_some() => Err("--notify-on-no-change needs --watch".into()),
            (None, None) => Ok(None),
        }
    }
}

/// The job's watch: `None` for an ordinary job, `Err` for a record that is
/// not a valid watch (a hand-edited ledger).
pub fn of(job: &Job) -> Result<Option<Spec>, String> {
    match job.extra.get("watch") {
        None => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|e| format!("the job's watch record is invalid: {e}")),
    }
}

/// The rules of a watch job, checked on save and again before every check.
/// `extra` is the job's fields (its mode and `deliver` list).
fn validate(spec: &Spec, schedule: &str, extra: &Map<String, Value>) -> Result<(), String> {
    match tole_core::cron::Schedule::parse(schedule) {
        Ok(tole_core::cron::Schedule::Every(p))
            if (MIN_INTERVAL_SECS..=MAX_INTERVAL_SECS).contains(&p) => {}
        Ok(tole_core::cron::Schedule::Every(p)) => {
            return Err(format!(
                "the check interval must be between 5m and 1d, not {p}s"
            ))
        }
        _ => return Err("the schedule must be `@every <duration>`, the check interval".into()),
    }
    if spec.kind == super::watch::Kind::Command {
        let argv = tole_core::run_command::RunCommandTool::split_argv(&spec.target)?;
        if argv.is_empty() {
            return Err("the command is empty".into());
        }
        return tole_core::subprocess::check_destructive_argv(&argv, None, None);
    }
    if !check::plain_relative(&spec.target) {
        return Err(format!(
            "{}: must be a path inside the workdir (relative, no `..`)",
            spec.target
        ));
    }
    // A job whose own output lands in what it watches would fire itself every
    // interval: its `file:` deliveries, and the session an agent run writes
    // under `.tole`.
    let delivered = extra
        .get("deliver")
        .and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok())
        .unwrap_or_default();
    for p in delivered.iter().filter_map(|d| d.strip_prefix("file:")) {
        if check::within(&spec.target, p) {
            return Err(format!(
                "{}: the job's own `file:{p}` delivery writes inside the watched path, so \
                 every run would trigger the next; deliver somewhere else",
                spec.target
            ));
        }
    }
    if extra.get("mode").and_then(Value::as_str) != Some("script")
        && check::within(".tole", &spec.target)
    {
        return Err(format!(
            "{}: an agent run writes its session under .tole, so it would trigger itself",
            spec.target
        ));
    }
    Ok(())
}

/// Saves `watch` into a new job's fields (`create`, `edit`); `extra` already
/// holds the job's mode and deliveries.
pub fn save(
    watch: Option<&Spec>,
    schedule: &str,
    extra: &mut Map<String, Value>,
) -> Result<(), String> {
    if let Some(w) = watch {
        validate(w, schedule, extra)?;
        extra.insert("watch".into(), json!(w));
    }
    Ok(())
}

/// The last settled look at what `job` watches: `(key, fp)` of the newest
/// `done` that carries one and whose fire was claimed after the job version's
/// `at` (a fire claimed in the second of an edit predates it).
pub fn prior(state: &LedgerState, job: &Job) -> Option<(String, String)> {
    state
        .dones()
        .filter(|d| d.job_id == job.id)
        .filter_map(|d| {
            let w = d.usage.as_ref()?.get("watch")?;
            let (key, fp) = (w.get("key")?.as_str()?, w.get("fp")?.as_str()?);
            let claimed = state.fire(&d.fire_id)?.claimed_at;
            (claimed > job.at).then(|| ((d.at, claimed), key.to_string(), fp.to_string()))
        })
        .max_by_key(|(when, _, _)| *when)
        .map(|(_, key, fp)| (key, fp))
}

/// What a claimed tick run knows about its watch.
pub struct Watching {
    spec: Result<Spec, String>,
    prior: Option<(String, String)>,
}

/// The watch of a job claimed by a tick, with its baseline; `None` for an
/// ordinary job.
pub fn watching(state: &LedgerState, job: &Job) -> Option<Watching> {
    let spec = match of(job) {
        Ok(None) => return None,
        Ok(Some(s)) => Ok(s),
        Err(e) => Err(e),
    };
    Some(Watching {
        spec,
        prior: prior(state, job),
    })
}

/// A watch tick that goes on to run the job body.
pub struct Fired {
    /// Goes into the run's `usage.watch`.
    pub usage: Value,
    /// The change, as data, for an agent run (always read-only).
    pub trigger: Option<Trigger>,
}

/// True when `usage` is that of a check that settled without the body
/// (a baseline or no change): such a run keeps no output file.
pub fn no_change(usage: &Value) -> bool {
    usage
        .get("watch")
        .is_some_and(|w| w["changed"] == false && w.get("check_failed").is_none())
}

/// `usage` redacted like all run output, except the `watch` record: it holds
/// hashes and flags only, and a redaction that rewrote a hash (the shape
/// detector masks a high-entropy value under a field named `key`) would make
/// every later check a new baseline.
pub fn redact_usage(secrets: &tole_core::secrets::SecretSet, usage: &Value) -> Value {
    let mut out = secrets.redact_value(usage);
    if let (Some(w), Some(o)) = (usage.get("watch"), out.as_object_mut()) {
        o.insert("watch".into(), w.clone());
    }
    out
}

/// A run line for `tole cron runs`: the status, and what the check found.
pub fn status_word(status: Option<RunStatus>, usage: Option<&Value>) -> String {
    let base = super::status_word(status, "running");
    let Some(w) = usage.and_then(|u| u.get("watch")) else {
        return base;
    };
    let what = match () {
        () if w.get("check_failed").is_some() => "check failed",
        () if w["baseline"] == true => "baseline",
        () if w["changed"] == true => "changed",
        () => "no change",
    };
    format!("{base} (watch: {what})")
}

fn settle(status: RunStatus, output: String, watch: Value, error: Option<String>) -> RunResult {
    RunResult {
        status,
        session_id: None,
        output,
        usage: json!({"tokens": 0, "error": error, "watch": watch}),
    }
}

/// The check of a claimed watch run, outside the ledger lock. `Ok` runs the
/// body; `Err` is the run, settled without it.
pub fn gate(
    job: &Job,
    w: &Watching,
    cron_dir: &Path,
    fire_id: &str,
    cancel: &CancelToken,
) -> Result<Fired, RunResult> {
    let failed = |e: String| {
        let status = if e == tole_core::subprocess::CANCELLED {
            RunStatus::Cancelled
        } else {
            RunStatus::Error
        };
        let out = format!("watch check failed: {e}");
        settle(
            status,
            out,
            json!({"changed": false, "check_failed": true}),
            Some(e),
        )
    };
    let spec = w.spec.as_ref().map_err(|e| failed(e.clone()))?;
    validate(spec, &job.schedule, &job.extra).map_err(failed)?;
    let seen = check::observe(job, spec, cron_dir, cancel).map_err(failed)?;
    let record = |changed: bool, baseline: bool| json!({"changed": changed, "baseline": baseline, "key": seen.key, "fp": seen.fp});
    let quiet = |baseline: bool, line: &str| {
        let out = if spec.notify_on_no_change {
            format!("{line}: {}\n", spec.label())
        } else {
            "[SILENT]\n".to_string()
        };
        settle(RunStatus::Ok, out, record(false, baseline), None)
    };
    match &w.prior {
        Some((key, fp)) if *key == seen.key => {
            if *fp == seen.fp {
                return Err(quiet(false, "no change"));
            }
            let before = context::load(cron_dir, job, fp);
            let said = context::describe(spec, &seen, before.as_ref());
            context::store(cron_dir, job, &seen);
            Ok(Fired {
                usage: record(true, false),
                trigger: Some(Trigger {
                    context: context::context(job, spec, fire_id, &said),
                    read_only: true,
                }),
            })
        }
        // No baseline yet (first look, or the job was edited or resumed), or
        // another target than the baseline's: this look is the baseline.
        _ => {
            context::store(cron_dir, job, &seen as &Observed);
            Err(quiet(true, "baseline"))
        }
    }
}
