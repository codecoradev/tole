//! Review gate before `git commit` (#534): when the cora agent-as-reviewer
//! tools are attached, a commit is refused until the STAGED diff has been
//! reviewed.
//!
//! tole does not judge, hash or record anything itself. cora >= 0.20.0
//! already owns the record: `mcp_cora_cora_review_finalize` leaves a marker
//! bound to the exact change set of the staged diff (cora's commit gate,
//! cora #674), and `cora hook verify` answers "may this staged diff be
//! committed?" with an exit code (0 validated or nothing to review, 10
//! validated but the verdict blocks, 11 not validated). The gate asks that
//! question before the commit runs, so tole and cora cannot disagree about
//! what "this diff" is.
//!
//! What it guards, and what it does not:
//! - the `git` tool's `commit` op, and `run_command` / `job_start` whose
//!   argv is `git commit` (behind `env`, `VAR=x` and git's global options),
//!   because the dedicated tool alone would leave `run_command` as the way
//!   around it;
//! - it is a process guardrail for a cooperating agent, NOT a security
//!   boundary (the approver is): `sh -c "git commit"`, a script, a git alias
//!   or `merge` / `cherry-pick` / `am` create commits it does not see, and
//!   the review is judged by the same model that wrote the change.
//! - it fails OPEN on tooling trouble (cora too old for `hook verify`, not
//!   runnable, timing out): one warning, commits are not gated.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tole_core::run_command::RunCommandTool;
use tole_core::scratch::SessionScope;
use tole_core::tool::{Risk, Tool};

/// Name of the env var that picks the policy (`--review-gate` sets it).
pub const ENV: &str = "TOLE_REVIEW_GATE";

/// How long `cora hook verify` may take. It only reads the index and one
/// small marker file.
const VERIFY_TIMEOUT: Duration = Duration::from_secs(15);

/// What the gate does with a commit whose staged diff is not validated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Policy {
    /// Never gate.
    Off,
    /// Let the commit through, with a note in the tool result.
    Warn,
    /// Refuse the commit (the default).
    Block,
}

impl Policy {
    pub fn as_str(self) -> &'static str {
        match self {
            Policy::Off => "off",
            Policy::Warn => "warn",
            Policy::Block => "block",
        }
    }

    /// `TOLE_REVIEW_GATE`: unset or empty = the default (`block`); anything
    /// that is not `off|warn|block` is an error, never a silent default.
    pub fn from_env(env: &dyn Fn(&str) -> Option<String>) -> Result<Policy, String> {
        match env(ENV)
            .map(|v| v.trim().to_ascii_lowercase())
            .filter(|v| !v.is_empty())
            .as_deref()
        {
            None => Ok(Policy::Block),
            Some("off") => Ok(Policy::Off),
            Some("warn") => Ok(Policy::Warn),
            Some("block") => Ok(Policy::Block),
            Some(other) => Err(format!(
                "{ENV}={other:?} is not valid: use off, warn or block"
            )),
        }
    }
}

/// What `cora hook verify` said.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// Exit 0: validated, or nothing reviewable is staged.
    Validated,
    /// Exit 10: reviewed, and the verdict blocks the commit.
    Blocking,
    /// Exit 11: no usable review of this staged diff.
    NotValidated,
    /// Anything else: cora is too old (a usage error), missing, or broken.
    Unavailable(String),
}

/// The gate's decision for one commit attempt.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Proceed,
    /// Proceed, with this note for the tool result (`warn`, or a one-time
    /// "gate unavailable").
    Note(String),
    Refuse(String),
}

/// Shared by the wrapped tools of one session. Inactive until the review
/// tools are known to be registered ([`Gate::activate`]): a gate with no way
/// to get a review would only lock the agent out.
pub struct Gate {
    policy: Policy,
    workdir: PathBuf,
    cora_bin: PathBuf,
    active: AtomicBool,
    warned_unavailable: AtomicBool,
}

impl Gate {
    pub fn new(policy: Policy, workdir: PathBuf) -> Arc<Gate> {
        Self::with_cora_bin(policy, workdir, PathBuf::from("cora"))
    }

    /// Tests point the gate at a fake cora.
    pub fn with_cora_bin(policy: Policy, workdir: PathBuf, bin: PathBuf) -> Arc<Gate> {
        Arc::new(Gate {
            policy,
            workdir,
            cora_bin: bin,
            active: AtomicBool::new(false),
            warned_unavailable: AtomicBool::new(false),
        })
    }

    /// Start gating: the review tools are registered.
    pub fn activate(&self) {
        self.active.store(true, Ordering::SeqCst);
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    pub fn policy(&self) -> Policy {
        self.policy
    }

    /// Ask cora about the repository at `dir` (cora reads the staged diff of
    /// the repo it is run in, so `dir` must be where the commit will happen).
    fn verify(&self, dir: &Path) -> Outcome {
        let mut cmd = Command::new(&self.cora_bin);
        cmd.args(["hook", "verify", "--quiet"]).current_dir(dir);
        tole_core::subprocess::scrub_env_for(&mut cmd, "cora");
        match tole_core::subprocess::run_with_timeout(&mut cmd, VERIFY_TIMEOUT) {
            Ok(out) => match out.status.code() {
                Some(0) => Outcome::Validated,
                Some(10) => Outcome::Blocking,
                Some(11) => Outcome::NotValidated,
                Some(2) => Outcome::Unavailable(
                    "this cora has no `hook verify` (needs cora >= 0.20.0)".into(),
                ),
                other => Outcome::Unavailable(format!("`cora hook verify` exited {other:?}")),
            },
            Err(e) => Outcome::Unavailable(e),
        }
    }

    /// Decide for one `git commit` attempt in the session's repository.
    pub fn check_commit(&self) -> Decision {
        self.check_commit_in(&self.workdir)
    }

    /// Where a commit with these `git -C` arguments happens: each `-C` is
    /// relative to the previous one, the first to the session directory.
    pub fn commit_dir(&self, c_paths: &[String]) -> PathBuf {
        c_paths
            .iter()
            .fold(self.workdir.clone(), |base, p| base.join(p))
    }

    /// A commit this gate cannot verify (it redirects git to another git
    /// dir or work tree): refused under `block`, noted under `warn`.
    pub fn unverifiable(&self, why: &str) -> Decision {
        if !self.is_active() || self.policy == Policy::Off {
            return Decision::Proceed;
        }
        let msg = format!(
            "git commit refused by the review gate: {why}, so the review of the staged diff cannot be checked. Run the commit in the workspace repository (git -C <dir> is fine) without redirecting git's git dir or work tree."
        );
        match self.policy {
            Policy::Block => {
                Decision::Refuse(format!("{msg} (operator: {ENV}=warn or off changes this)"))
            }
            _ => Decision::Note(format!(
                "review gate (warn): {}",
                msg.replacen("refused by the review gate: ", "would be refused: ", 1)
            )),
        }
    }

    /// Like [`Gate::check_commit`] for the repository at `dir`.
    pub fn check_commit_in(&self, dir: &Path) -> Decision {
        if !self.is_active() || self.policy == Policy::Off {
            return Decision::Proceed;
        }
        let msg = match self.verify(dir) {
            Outcome::Validated => return Decision::Proceed,
            Outcome::Unavailable(why) => {
                if self.warned_unavailable.swap(true, Ordering::SeqCst) {
                    return Decision::Proceed;
                }
                let note = format!("review gate unavailable, commits are not gated: {why}");
                eprintln!("tole: {note}");
                return Decision::Note(note);
            }
            Outcome::Blocking => "git commit refused by the review gate: the review verdict for \
                the staged diff BLOCKS the commit. Fix the findings, re-stage, review the new \
                diff again (mcp_cora_cora_review_prepare, then mcp_cora_cora_review_finalize \
                with the SAME diff), and retry."
                .to_string(),
            Outcome::NotValidated => "git commit refused by the review gate: the staged diff \
                has not been reviewed. Get it (git tool: op diff, staged true), call \
                mcp_cora_cora_review_prepare with it, judge it yourself, call \
                mcp_cora_cora_review_finalize with the SAME diff and your findings, then retry \
                the commit. Staging more changes after the review makes it stale."
                .to_string(),
        };
        match self.policy {
            Policy::Block => {
                Decision::Refuse(format!("{msg} (operator: {ENV}=warn or off changes this)"))
            }
            _ => Decision::Note(format!(
                "review gate (warn): {}",
                msg.replacen("refused by the review gate: ", "would be refused: ", 1)
            )),
        }
    }
}

/// What `git commit` an argv is, when it is one.
#[derive(Debug, PartialEq, Eq)]
pub enum CommitCall {
    /// A commit in the directory reached through these `git -C` arguments
    /// (none = the session directory).
    In(Vec<String>),
    /// A commit that redirects git's git dir or work tree (`--git-dir`,
    /// `--work-tree`, `GIT_DIR=`, `-c core.worktree=`, ...): the staged diff
    /// cora would look at is not necessarily the one git commits.
    Redirected(String),
}

/// Environment variables that point git somewhere other than the directory
/// it runs in.
const GIT_REDIRECT_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
];

/// Classify `argv`: `None` unless it runs `git commit` (through `env` and
/// `VAR=value` prefixes, a path to git, and git's global options). Aliases
/// cannot be resolved and are not seen.
pub fn git_commit_call(argv: &[String]) -> Option<CommitCall> {
    let mut redirect: Option<String> = None;
    let mut note = |name: &str| {
        redirect.get_or_insert_with(|| format!("it sets {name}"));
    };
    let mut i = 0;
    // `env [-i] [-u NAME] [VAR=val ...] cmd` and bare `VAR=val cmd`.
    while let Some(tok) = argv.get(i) {
        let base = tok.rsplit('/').next().unwrap_or(tok);
        if base == "env" {
            i += 1;
            while let Some(t) = argv.get(i) {
                if t == "-C" || t == "--chdir" || t == "-S" {
                    // The commit would land in a directory we cannot resolve.
                    note("env -C");
                    i += 2;
                } else if t.starts_with("-C") || t.starts_with("--chdir=") || t.starts_with("-S") {
                    note("env -C");
                    i += 1;
                } else if t == "-u" || t == "--unset" {
                    i += 2;
                } else if t.starts_with('-') {
                    i += 1;
                } else if let Some((name, _)) = t.split_once('=') {
                    if GIT_REDIRECT_ENV.contains(&name) {
                        note(name);
                    }
                    i += 1;
                } else {
                    break;
                }
            }
        } else if tok.contains('=') && !tok.starts_with('-') && !tok.starts_with('/') {
            let name = tok.split('=').next().unwrap_or_default();
            if GIT_REDIRECT_ENV.contains(&name) {
                note(name);
            }
            i += 1;
        } else {
            break;
        }
    }
    let prog = argv.get(i)?;
    if prog.rsplit('/').next() != Some("git") {
        return None;
    }
    i += 1;
    let mut c_paths = Vec::new();
    while let Some(tok) = argv.get(i) {
        if !tok.starts_with('-') {
            if tok != "commit" {
                return None;
            }
            return Some(match redirect {
                Some(why) => CommitCall::Redirected(why),
                None => CommitCall::In(c_paths),
            });
        }
        match tok.as_str() {
            "-C" => {
                if let Some(p) = argv.get(i + 1) {
                    c_paths.push(p.clone());
                }
                i += 2;
            }
            "-c" | "--config-env" => {
                // Config can move the work tree or git dir.
                let kv = argv.get(i + 1).map(String::as_str).unwrap_or_default();
                let key = kv
                    .split('=')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if key.starts_with("core.worktree") || key.starts_with("core.gitdir") {
                    note(&format!("-c {key}"));
                }
                i += 2;
            }
            "--git-dir" | "--work-tree" => {
                note(tok);
                i += 2;
            }
            t if t.starts_with("--git-dir=") || t.starts_with("--work-tree=") => {
                note(t.split('=').next().unwrap_or(t));
                i += 1;
            }
            "--namespace" | "--super-prefix" | "--exec-path" => i += 2,
            t if t.starts_with("-C") && t.len() > 2 => {
                c_paths.push(t[2..].to_string());
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

/// True when `argv` runs `git commit`.
pub fn is_git_commit(argv: &[String]) -> bool {
    git_commit_call(argv).is_some()
}

/// Which input shape a wrapped tool takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The `git` tool: `{"op": "commit", ...}`.
    Git,
    /// `run_command` / `job_start`: `{"command": "git commit -m x"}`.
    Command,
}

/// Tool decorator: unchanged except that a `git commit` is asked of the
/// [`Gate`] first. Everything else passes through untouched.
pub struct Gated {
    inner: Box<dyn Tool>,
    gate: Arc<Gate>,
    kind: Kind,
}

impl Gated {
    pub fn new(inner: Box<dyn Tool>, gate: Arc<Gate>, kind: Kind) -> Self {
        Self { inner, gate, kind }
    }

    /// `None` = not a commit; `Some(decision)` = what the gate says about it.
    fn decide(&self, input: &Value) -> Option<Decision> {
        match self.kind {
            Kind::Git => (input.get("op").and_then(Value::as_str) == Some("commit"))
                .then(|| self.gate.check_commit()),
            Kind::Command => {
                let argv = input
                    .get("command")
                    .and_then(Value::as_str)
                    .and_then(|line| RunCommandTool::split_argv(line).ok())?;
                Some(match git_commit_call(&argv)? {
                    CommitCall::In(c) => self.gate.check_commit_in(&self.gate.commit_dir(&c)),
                    CommitCall::Redirected(why) => self.gate.unverifiable(&why),
                })
            }
        }
    }
}

impl Tool for Gated {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn risk(&self) -> Risk {
        self.inner.risk()
    }
    fn is_poll(&self) -> bool {
        self.inner.is_poll()
    }
    fn describe(&self, input: &Value) -> String {
        self.inner.describe(input)
    }
    fn approval_target(&self, input: &Value) -> Option<String> {
        self.inner.approval_target(input)
    }
    fn action_summary(&self, input: &Value) -> Option<tole_core::action_summary::ActionSummary> {
        self.inner.action_summary(input)
    }
    fn result_preview(&self, output: &Value) -> Option<String> {
        self.inner.result_preview(output)
    }
    fn summary(&self) -> String {
        self.inner.summary()
    }
    fn spec(&self) -> Option<Value> {
        self.inner.spec()
    }
    fn bind_session(&self, scope: &Arc<SessionScope>) {
        self.inner.bind_session(scope);
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        let Some(decision) = self.decide(&input) else {
            return self.inner.execute(input);
        };
        match decision {
            Decision::Refuse(msg) => Err(msg),
            Decision::Proceed => self.inner.execute(input),
            Decision::Note(note) => {
                let mut out = self.inner.execute(input)?;
                match out.as_object_mut() {
                    Some(map) => {
                        map.insert("review_gate".into(), json!(note));
                    }
                    None => out = json!({ "result": out, "review_gate": note }),
                }
                Ok(out)
            }
        }
    }
}

/// `tole doctor`'s one line about the gate.
pub fn doctor_line(env: &dyn Fn(&str) -> Option<String>, workdir: &Path) -> String {
    let policy = match Policy::from_env(env) {
        Ok(p) => p,
        Err(e) => return format!("  ✗ review gate: {e}"),
    };
    if policy == Policy::Off {
        return format!("  - review gate: off ({ENV}=off)");
    }
    let mut cmd = Command::new("cora");
    cmd.args(["hook", "verify", "--help"]).current_dir(workdir);
    match tole_core::subprocess::run_with_timeout(&mut cmd, Duration::from_secs(5)) {
        Ok(o) if o.status.success() => format!(
            "  ✓ review gate: {} (git commit needs a reviewed staged diff while the cora review tools are attached)",
            policy.as_str()
        ),
        Ok(_) => format!(
            "  - review gate: {} but this cora has no `hook verify` (needs cora >= 0.20.0): commits are not gated",
            policy.as_str()
        ),
        Err(_) => format!(
            "  - review gate: {} but cora is not installed: commits are not gated",
            policy.as_str()
        ),
    }
}

#[cfg(test)]
#[path = "../tests/unit/review_gate_tests.rs"]
mod tests;
