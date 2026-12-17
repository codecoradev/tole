//! Running one argv as a cron job's process (#579, #1392): a script job
//! ([`run_script`]) and the check of a `command` watch ([`run_argv`]) go
//! through the same launcher ([`super::launch`]): argv (no shell), the job's
//! workdir, the secret-shaped environment scrubbed, the sandbox consumer, the
//! job's `timeout_secs`, killed when the run is cancelled.

use std::path::Path;
use std::time::{Duration, Instant};

use tole_core::cancel::CancelToken;
use tole_core::ledger::{Job, RunStatus};

use super::{field, DEFAULT_TIMEOUT_SECS};

/// Largest run output kept (bytes); the rest is cut with a marker.
pub const MAX_OUTPUT: usize = 1 << 20;

/// The outcome of one script run.
#[derive(Debug, Clone)]
pub struct ScriptOutput {
    pub status: RunStatus,
    pub stdout: String,
    pub exit_code: Option<i32>,
    pub duration_ms: u128,
    pub error: Option<String>,
    /// The script ran inside the sandbox (`[sandbox.consumers] cron`).
    pub sandboxed: bool,
    /// The sandbox refused the run (or its launcher failed): the script did
    /// not run, or did not end, and the status is `error` whatever happened.
    pub refused: bool,
    /// Length and SHA-256 of the raw stdout, before the lossy text above and
    /// the cut at [`MAX_OUTPUT`] (a `command` watch fingerprints these).
    pub raw: Raw,
}

/// The raw stdout of a run: its length (over [`MAX_OUTPUT`] it was cut) and hash.
#[derive(Debug, Clone, Default)]
pub struct Raw {
    pub len: usize,
    pub sha256: String,
}

fn failed(start: Instant, status: RunStatus, error: String) -> ScriptOutput {
    ScriptOutput {
        status,
        stdout: String::new(),
        exit_code: None,
        duration_ms: start.elapsed().as_millis(),
        error: Some(error),
        sandboxed: false,
        refused: false,
        raw: Raw::default(),
    }
}

/// Runs a script job: argv (no shell), cwd = the job's workdir, the
/// secret-shaped environment scrubbed, a hard timeout, killed when
/// `cancel` is set. Zero tokens.
pub fn run_script(job: &Job, cron_dir: &Path, cancel: &CancelToken) -> ScriptOutput {
    let line = field(job, "script").unwrap_or_default();
    match tole_core::run_command::RunCommandTool::split_argv(line) {
        Ok(a) if !a.is_empty() => run_argv(job, &a, cron_dir, cancel),
        Ok(_) => failed(Instant::now(), RunStatus::Error, "empty script".into()),
        Err(e) => failed(Instant::now(), RunStatus::Error, e),
    }
}

/// Runs `argv` for `job`: the one launcher of [`run_script`] and of a
/// `command` watch check, with the job's `timeout_secs`, stdout capped at
/// [`MAX_OUTPUT`].
pub fn run_argv(job: &Job, argv: &[String], cron_dir: &Path, cancel: &CancelToken) -> ScriptOutput {
    let start = Instant::now();
    // Re-checked at run time: the log may have been edited by hand.
    if let Err(e) = tole_core::subprocess::check_destructive_argv(argv, None, None) {
        return failed(start, RunStatus::Error, e);
    }
    let timeout = job
        .extra
        .get("timeout_secs")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(DEFAULT_TIMEOUT_SECS);
    // The one launcher (#748 slice 3): plain, or in the sandbox when
    // `[sandbox.consumers] cron` is on. A refusal is a failed run that says so.
    let mut prepared = match super::launch::prepare(job, argv, cron_dir) {
        Ok(p) => p,
        Err(why) => return refuse(why, start),
    };
    let sandboxed = prepared.sandboxed();
    let ran = tole_core::subprocess::run_with_timeout_or_cancel(
        &mut prepared.cmd,
        Duration::from_secs(timeout),
        cancel,
    );
    match ran {
        Ok(out) => {
            if let Some(why) = prepared.launcher_failure(&out) {
                return refuse(why, start);
            }
            let raw = Raw {
                len: out.stdout.len(),
                sha256: tole_core::discussion::sha256_hex(&out.stdout),
            };
            let mut stdout = String::from_utf8_lossy(&out.stdout).into_owned();
            if stdout.len() > MAX_OUTPUT {
                let mut cut = MAX_OUTPUT;
                while !stdout.is_char_boundary(cut) {
                    cut -= 1;
                }
                stdout.truncate(cut);
                stdout.push_str("\n[output truncated]\n");
            }
            ScriptOutput {
                status: if out.status.success() {
                    RunStatus::Ok
                } else {
                    RunStatus::Error
                },
                stdout,
                exit_code: out.status.code(),
                duration_ms: start.elapsed().as_millis(),
                error: None,
                sandboxed,
                refused: false,
                raw,
            }
        }
        Err(e) if e == tole_core::subprocess::CANCELLED => failed(start, RunStatus::Cancelled, e),
        // The launcher could not even be started: nothing ran.
        Err(e) if sandboxed && e.starts_with(tole_core::subprocess::SPAWN_FAILED) => {
            refuse(prepared.spawn_failure(e), start)
        }
        Err(e) => failed(start, RunStatus::Error, e),
    }
}

/// A script run that never ran because the sandbox refused it (or its
/// launcher failed): an `error` run whose output and `usage.error` carry the
/// reason, so `tole cron runs`, `GET /cron/runs` and the delivery targets show
/// it. Never an `ok`.
fn refuse(why: String, start: Instant) -> ScriptOutput {
    ScriptOutput {
        status: RunStatus::Error,
        stdout: format!("{why}\n"),
        exit_code: None,
        duration_ms: start.elapsed().as_millis(),
        error: Some(why),
        sandboxed: false,
        refused: true,
        raw: Raw::default(),
    }
}
