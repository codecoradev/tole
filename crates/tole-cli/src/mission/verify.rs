//! The `--verify` gate of a mission: run the owner's command and say what it came to.

use tole_core::subprocess::run_with_timeout;

/// Failure to run the verify command to completion, with the real cause
/// (spawn failure, wait error or timeout), not always "timed out".
pub(super) fn verify_run_error(cause: &str, timeout: std::time::Duration) -> String {
    format!(
        "verify command did not complete: {cause} (--verify-timeout is {}s)",
        timeout.as_secs()
    )
}

/// Run the `--verify` command (sh -c, operator-budgeted timeout) and say what
/// it came to: passed (exit 0), failed (output tail for the model) or refused.
///
/// The command is the owner's, but what it runs is usually code the agent
/// just wrote (`cargo test` runs build scripts and tests), with no
/// approval: it gets the ENV-1 scrub as its own consumer, which receives no
/// secret unless a `[secrets]` entry grants one to `verify` (#676).
///
/// With `[sandbox.consumers] verify` on (#748) the same `sh -c` runs in the
/// `command` profile instead. A mission is unattended, so `optional` counts as
/// `required`, and a required but missing sandbox is a [`Verify::Refused`],
/// never a pass. So is one that fails to start the command (the launcher
/// failing is not the command failing; the model must not be told to fix it):
/// a launcher spawn error, or a non-zero exit with no exit code of the command.
pub(super) fn run_verify(cmd: &str, timeout: std::time::Duration) -> Verify {
    use tole_core::sandbox::command::{command_in_cwd, Consumer, Launched};
    let Launched { cmd: mut c, report } =
        match command_in_cwd(Consumer::Verify, "sh", &["-c".to_string(), cmd.into()]) {
            Ok(l) => l,
            Err(why) => return Verify::Refused(why),
        };
    tole_core::subprocess::scrub_env_for(&mut c, tole_core::secret_release::VERIFY);
    let out = match run_with_timeout(&mut c, timeout) {
        Ok(o) => o,
        Err(e) if report.is_some() && e.starts_with(tole_core::subprocess::SPAWN_FAILED) => {
            return Verify::Refused(format!("verify: not run, the sandbox did not start ({e})"))
        }
        Err(e) => return Verify::Failed(verify_run_error(&e, timeout)),
    };
    if out.status.success() {
        return Verify::Passed;
    }
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    let tail: String = {
        let chars: Vec<char> = text.chars().collect();
        let start = chars.len().saturating_sub(800);
        chars[start..].iter().collect()
    };
    if let (Some(report), Some(code)) = (report, out.status.code()) {
        if report.command_exit_code() != Some(code) {
            return Verify::Refused(format!(
                "verify: not run, the sandbox failed before or while starting the command \
                 (bwrap exit {code}): {}",
                tail.trim()
            ));
        }
    }
    Verify::Failed(format!(
        "verify FAILED (exit {}):\n{}",
        out.status.code().unwrap_or(-1),
        tail
    ))
}

/// What running the `--verify` command came to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Verify {
    /// Exit 0.
    Passed,
    /// Ran and failed, or did not complete: the tail goes back to the model.
    Failed(String),
    /// Not run: the owner's required sandbox is unavailable (#748). The model
    /// cannot fix that: never retried, never a pass (`verify_refused`).
    Refused(String),
}
