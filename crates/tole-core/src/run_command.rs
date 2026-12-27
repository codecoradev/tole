//! `run_command` tool (B4): generic dynamic command execution.
//!
//! Design (owner-approved, TOML DSL rejected for UX):
//! - Input is a single command line string; it is **split to argv** with a
//!   small shlex-compatible splitter — there is NO shell involved. The
//!   approval prompt shows the exact argv, so what the user approves is
//!   what runs.
//! - Runs with cwd jailed to the session workdir and a hard timeout.
//! - Risk ceiling is `Write` — structurally below Destructive; it can
//!   never be auto-allowed via `--yes` in a way that bypasses the gate.
//!
//! The splitter supports: whitespace separation, single quotes (no
//! escapes inside), double quotes (backslash-escapes `"` `\` `$` and
//! backtick), and backslash-escaping of the next char outside quotes.

use crate::action_summary::{redacted_text, ActionEffect, ActionKind, ActionSummary};
use crate::subprocess::{run_with_timeout, SUBPROCESS_TIMEOUT};
use crate::tool::{Risk, Tool};
use serde_json::{json, Value};
use std::path::PathBuf;

/// Appended to the summary of `run_command` and `job_start` when their
/// consumer runs in the sandbox: the `.git` directory is read-only there, so a
/// git write fails with a read-only error, and the model needs the way out.
pub(crate) const GIT_NOTE: &str = " Inside the sandbox the .git directory is read-only: git write \
    operations (add, commit) fail there, use the git tool, which runs outside it.";

/// Generic command runner. `cwd` is the jail: the command runs with this
/// working directory and cannot be re-pointed via the input.
#[derive(Debug, Clone)]
pub struct RunCommandTool {
    /// Jail directory (the session cwd).
    pub cwd: PathBuf,
    /// Child-agent mode (#171): additionally refuse spawning the tole
    /// binary itself — a child session bypassing the depth cap via
    /// run_command is the verified escape hatch (2026-10-05).
    pub child_agent_mode: bool,
    /// The secret release for its children (#598); `None`: the process's.
    pub release: Option<crate::secret_release::Release>,
    /// The session's scope, bound when the tool joins a registry (#1491).
    scope: std::sync::OnceLock<std::sync::Arc<crate::scratch::SessionScope>>,
}

impl RunCommandTool {
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            child_agent_mode: false,
            release: None,
            scope: Default::default(),
        }
    }

    pub fn in_child_agent_mode(mut self) -> Self {
        self.child_agent_mode = true;
        self
    }

    /// Split a command line into argv (shlex-compatible subset). Public
    /// for tests. Returns an error string for unterminated quotes.
    pub fn split_argv(line: &str) -> Result<Vec<String>, String> {
        let mut argv: Vec<String> = Vec::new();
        let mut cur = String::new();
        let mut chars = line.chars().peekable();
        let mut started = false; // seen a non-space char for the current token
        while let Some(c) = chars.next() {
            match c {
                ' ' | '\t' | '\n' => {
                    if started {
                        argv.push(std::mem::take(&mut cur));
                        started = false;
                    }
                }
                '\'' => {
                    started = true;
                    loop {
                        match chars.next() {
                            Some('\'') => break,
                            Some(ch) => cur.push(ch),
                            None => return Err("unterminated single quote".into()),
                        }
                    }
                }
                '"' => {
                    started = true;
                    loop {
                        match chars.next() {
                            Some('"') => break,
                            Some('\\') => match chars.next() {
                                Some(e @ ('"' | '\\' | '$' | '`')) => cur.push(e),
                                Some(other) => {
                                    cur.push('\\');
                                    cur.push(other);
                                }
                                None => return Err("unterminated escape".into()),
                            },
                            Some(ch) => cur.push(ch),
                            None => return Err("unterminated double quote".into()),
                        }
                    }
                }
                '\\' => {
                    started = true;
                    match chars.next() {
                        Some(e) => cur.push(e),
                        None => return Err("trailing backslash".into()),
                    }
                }
                other => {
                    started = true;
                    cur.push(other);
                }
            }
        }
        if started {
            argv.push(cur);
        }
        Ok(argv)
    }
}

/// A `command` line as a human must see it: split exactly as the tool splits
/// it (no shell), each token re-quoted by [`quote_for_display`] so token
/// boundaries survive (`printf 'a b'` is not `printf a b`, cora full-scan
/// #16). `Err` carries the split error; the caller flags it as unparsable.
pub(crate) fn display_command(line: &str) -> Result<String, String> {
    RunCommandTool::split_argv(line).map(|argv| {
        argv.iter()
            .map(|a| quote_for_display(a))
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// The summary of a call that runs a program from a `command` line
/// (`run_command`, `job_start`): the target is the command as `describe` shows
/// it (same quoting), the preview is `$ ` plus the same text. A line that does
/// not split is flagged `<unparsable command: ...>` and shown as sent. Never
/// inside the workspace for the summary's purposes: a program is not confined
/// by the jail. A `note` is the first preview line; bounded with the rest, once,
/// so the count of lines left out is the true one.
pub(crate) fn command_summary(input: &Value, note: Option<&str>) -> ActionSummary {
    let line = input
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("<missing command>");
    let (target, preview) = match display_command(line) {
        Ok(shown) => (shown.clone(), format!("$ {shown}")),
        Err(e) => (
            format!("<unparsable command: {e}> {line}"),
            format!("$ {line}"),
        ),
    };
    // A newline inside a quoted token starts a marked line, so no line of the
    // command can imitate a note of the tool. Redacted first: the mark must
    // not split a secret that spans lines.
    let preview = redacted_text(&preview).replace('\n', "\n> ");
    ActionSummary::new(
        ActionKind::RunProgram,
        target,
        ActionEffect::RunsProgram,
        false,
    )
    .with_preview(
        note.map(str::trim_end)
            .into_iter()
            .chain(preview.split('\n')),
    )
}

impl RunCommandTool {
    /// RC-1 with its one exception (#1491): the refusal of `argv`, or the
    /// targets of a recursive `rm` of only what this session created (empty
    /// for a command RC-1 does not refuse).
    fn clear(&self, argv: &[String]) -> Result<Vec<std::path::PathBuf>, String> {
        let Err(refusal) = crate::program_path::check_command_argv(argv, &self.cwd) else {
            return Ok(Vec::new());
        };
        self.scope
            .get()
            .and_then(|s| crate::authored::rm_targets(argv, &self.cwd, s.ledger()))
            .ok_or(refusal)
    }

    /// The note when `execute` would run `input` only through the exception.
    /// Display only: `execute` checks again. It goes BEFORE the command, where
    /// no command text can imitate it and no cut can drop it.
    fn own_files_note(&self, input: &Value) -> Option<&'static str> {
        let argv = Self::split_argv(input.get("command")?.as_str()?).ok()?;
        let cleared = self.clear(&argv).ok()?;
        if self.child_agent_mode {
            crate::agents::check_child_agent_argv(&argv).ok()?;
        }
        crate::session_guard::check_session_argv(&argv, &self.cwd).ok()?;
        (!cleared.is_empty()).then_some(crate::authored::OWN_FILES_NOTE)
    }
}

impl Tool for RunCommandTool {
    fn name(&self) -> &str {
        "run_command"
    }

    fn risk(&self) -> Risk {
        // Generic execution is at least Write. The ceiling is structural:
        // Destructive is reserved for explicit delete-like tools with
        // their own gates; run_command never classifies itself higher.
        Risk::Write
    }

    fn action_summary(&self, input: &Value) -> Option<ActionSummary> {
        Some(command_summary(input, self.own_files_note(input)))
    }

    fn summary(&self) -> String {
        let mut s = String::from(
            "Run one command (program plus arguments, no shell) in the workspace and return its output. \
             Temporary files that do not belong in the workspace go in the directory named by the \
             TOLE_SCRATCH variable of the command (read it with `printenv TOLE_SCRATCH`; unset when \
             there is none); tole removes it when the session ends, so never use /tmp.",
        );
        if crate::sandbox::command::consumers().run_command != crate::sandbox::Mode::Off {
            s.push_str(GIT_NOTE);
        }
        s
    }

    fn describe(&self, input: &Value) -> String {
        let line = input
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("<missing command>");
        match display_command(line) {
            // Tokens with whitespace/quotes/metacharacters stay re-quoted so
            // the approval prompt preserves token boundaries (cora
            // full-scan #16): `printf 'a b'` and `printf a b` (two args)
            // must render differently.
            Ok(shown) => match self.own_files_note(input) {
                Some(note) => format!("{note}run: {shown}"),
                None => format!("run: {shown}"),
            },
            Err(e) => format!("run: <unparsable command: {e}>"),
        }
    }

    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "Command line to run. Split to argv with shell-like quoting (single/double quotes, backslash escapes); no shell features (pipes, &&, redirects) — those are literal argv characters. Runs with cwd jailed to the session directory."
                }
            },
            "required": ["command"]
        }))
    }

    fn bind_session(&self, scope: &std::sync::Arc<crate::scratch::SessionScope>) {
        let _ = self.scope.set(scope.clone());
    }

    fn execute(&self, input: Value) -> Result<Value, String> {
        let line = input
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| "input must be {\"command\": \"...\"}".to_string())?;
        if line.trim().is_empty() {
            return Err("command must not be empty".into());
        }
        let argv = Self::split_argv(line)?;
        let program = argv
            .first()
            .ok_or_else(|| "command produced an empty argv".to_owned())?;
        if program.is_empty() {
            return Err("program name must not be empty".into());
        }
        // No shell → no PATH trickery beyond what exec itself resolves.
        // RC-1 (threat model): destructive argv refused pre-spawn, via
        // the shared helper (also applied by job_start); a program written
        // as a path passes only as an executable file it is no worse than
        // its name for (#1286).
        let cleared = self.clear(&argv)?;
        if self.child_agent_mode {
            crate::agents::check_child_agent_argv(&argv)?;
        }
        // #684, every session kind: never the tole binary, never the
        // session marker.
        crate::session_guard::check_session_argv(&argv, &self.cwd)?;
        // The plain command, or `bwrap ... -- command` when the owner opted
        // in (`[sandbox.consumers] run_command`, #748); a refusal (required
        // sandbox, none available) is the tool's error. The approval above
        // this tool is unchanged: a sandbox never replaces it.
        let mut cmd = crate::sandbox::command::command_for(
            crate::sandbox::command::Consumer::RunCommand,
            &self.cwd,
            program,
            &argv[1..],
        )?;
        // Secret env never reaches children (threat-model ENV-1) unless a
        // `[secrets]` entry grants it to `run_command` (#598). With a
        // sandbox this scrubs the `bwrap` process, whose environment its
        // child inherits.
        let release = self
            .release
            .clone()
            .unwrap_or_else(crate::secret_release::release);
        crate::subprocess::scrub_env_with(&mut cmd, "run_command", &release);
        crate::session_guard::mark(&mut cmd);
        // #1491: the session's scratch directory, only where the child can
        // see it (the sandbox hides the data dir); never a parent's value.
        cmd.env_remove(crate::scratch::ENV_SCRATCH);
        let unsandboxed =
            crate::sandbox::command::consumers().run_command == crate::sandbox::Mode::Off;
        if let Some(dir) = self
            .scope
            .get()
            .filter(|_| unsandboxed)
            .and_then(|s| s.scratch_dir())
        {
            cmd.env(crate::scratch::ENV_SCRATCH, dir);
        }
        cmd.current_dir(&self.cwd);
        if let Some(s) = self.scope.get() {
            crate::authored::forget(s.ledger(), &cleared);
        }
        let out = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let status = out.status.code().unwrap_or(-1);
        let (stdout, stdout_truncated) = cap_output(&stdout, 4000);
        let (stderr, stderr_truncated) = cap_output(&stderr, 2000);
        Ok(json!({
            "status": status,
            "stdout": stdout,
            "stderr": stderr,
            "stdout_truncated": stdout_truncated,
            "stderr_truncated": stderr_truncated,
        }))
    }
}

/// Cap `s` to `budget` chars. Over budget, keep head and tail (build and
/// test failures sit at the END) joined by a marker stating the omitted
/// count; the marker counts against the budget. Returns (text, truncated).
fn cap_output(s: &str, budget: usize) -> (String, bool) {
    let total = s.chars().count();
    if total <= budget {
        return (s.to_owned(), false);
    }
    // Reserve room for the widest possible count so the result never
    // exceeds the budget.
    let overhead = "\n[...  characters omitted ...]\n".chars().count() + total.to_string().len();
    let Some(kept) = budget.checked_sub(overhead).filter(|k| *k > 0) else {
        // Budget too small for a marker: plain head truncation.
        return (s.chars().take(budget).collect(), true);
    };
    let (head, tail) = (kept / 2, kept - kept / 2);
    let mut out: String = s.chars().take(head).collect();
    out.push_str(&format!(
        "\n[... {} characters omitted ...]\n",
        total - kept
    ));
    out.extend(s.chars().skip(total - tail));
    (out, true)
}

/// Re-quote a single argv token for DISPLAY (cora full-scan #16):
/// tokens containing whitespace, quotes, or shell metacharacters get
/// single-quoted (with embedded single quotes widened to `'\''`) so an
/// approval prompt shows the true token boundaries — `printf 'a b'`
/// (one arg with a space) renders differently from `printf a b` (two
/// args).
fn quote_for_display(tok: &str) -> String {
    let needs_quoting = tok.is_empty()
        || tok.chars().any(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '\'' | '"' | '$' | '`' | ';' | '|' | '&' | '<' | '>' | '(' | ')' | '\\'
                )
        });
    if !needs_quoting {
        return tok.to_string();
    }
    format!("'{}'", tok.replace('\'', r"'\''"))
}

#[cfg(test)]
#[path = "../tests/unit/run_command_tests.rs"]
mod tests;
