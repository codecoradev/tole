//! `--no-config` is an owner-at-a-terminal flag (#855).
//!
//! It makes the project config and the USER config unread, so everything the
//! owner set there falls back to its default: the sandbox mode and
//! `[sandbox.consumers]`, the secret release policy, `[sensitive_files]`,
//! `[delegation]`, hooks, profiles and the approval allow/trust lists. A
//! process a session started (`TOLE_UNDER_SESSION`, a child agent, #684)
//! must not be able to drop the owner's policy that way, exactly as it
//! cannot pass `--sandbox` / `--no-sandbox` (`sandbox_flags`), and an
//! unattended face (`serve`, `acp`, `mcp`) has no human to answer for it.
//! An owner at a terminal keeps the flag: it is a debugging tool.
//!
//! The session marker is an environment variable: that part covers every
//! process tole itself started (child agents, delegated children, jobs) and
//! is defence in depth against a script that strips it, like the other #684
//! guards. So there is a second rule that does not depend on the marker (#867):
//! when the USER config sets `[sandbox]` (mode, profiles, consumers) or
//! `[secrets]`, `--no-config` also needs a terminal (stdin AND stderr), the same
//! rule as `--no-sandbox`. A script that strips the marker (`env -i`) has no
//! terminal, and a deliberate pty is the one thing that gets past it. When the
//! user config sets none of those keys there is nothing to protect and owner
//! scripts and CI keep working exactly as before. The user config is read only
//! to decide, fail closed: a file that cannot be inspected or parsed keeps the
//! strict behaviour. NOT a boundary (the marker and the terminal can both be
//! faked); the boundary is the command sandbox, which masks the data dir
//! (`[sandbox.consumers] run_command = "required"`). No new marker is added.

use crate::config::Config;
use std::path::Path;

/// What the host knows about this run.
#[derive(Debug, Clone)]
pub struct Context {
    /// A session started this process (`child_env::under_session`).
    pub under_session: bool,
    /// The subcommand is never attended (`serve`, `acp`, `mcp`).
    pub unattended_command: bool,
    /// stdin and stderr are both terminals (the `--no-sandbox` rule).
    pub tty: bool,
    /// What the USER config protects, as text for the refusal (`[sandbox]`,
    /// `[secrets]`, or that it could not be read); `None` when it sets none of
    /// them or does not exist. Only needs to be filled when `--no-config` is
    /// given.
    pub user_protects: Option<String>,
}

/// The policy keys of a user config that `--no-config` would drop and that a
/// terminal is therefore required for (#867): the `[sandbox]` table (mode,
/// profiles, servers, consumers) and a non-empty `[secrets]` table (anything
/// but the default release).
pub fn protected_keys(cfg: &Config) -> Option<String> {
    let mut keys: Vec<&str> = Vec::new();
    if cfg.sandbox.is_some() {
        keys.push("[sandbox]");
    }
    if cfg.secrets.as_ref().is_some_and(|s| !s.is_empty()) {
        keys.push("[secrets]");
    }
    (!keys.is_empty()).then(|| keys.join(" and "))
}

/// Reads the user config at `path` to decide, fail closed: `None` only when
/// there is no file (or no path) or the file sets none of the protected keys;
/// a file that cannot be inspected or does not parse is reported as protected
/// (the strict behaviour).
pub fn user_config_protects(path: Option<&Path>) -> Option<String> {
    let path = path?;
    match crate::config::user_config_present(path) {
        Ok(false) => None,
        Err(_) => Some("a user config that cannot be inspected".into()),
        Ok(true) => match crate::config::load(path) {
            Ok(cfg) => protected_keys(&cfg),
            Err(_) => Some("a user config that cannot be read or parsed".into()),
        },
    }
}

/// Decides `--no-config` (`given`). `Ok(())`: nothing to refuse. Every
/// refusal names the reason and the remedy.
pub fn check(given: bool, ctx: &Context) -> Result<(), String> {
    if !given {
        return Ok(());
    }
    if ctx.under_session {
        return Err(format!(
            "--no-config is refused under an agent session ({} or {} is set): it would drop the \
             owner's user config (sandbox, approvals, secret release); only the owner at a \
             terminal ignores the config files (issue #855)",
            tole_core::child_env::UNDER_SESSION,
            tole_core::child_env::DEPTH
        ));
    }
    if ctx.unattended_command {
        return Err(
            "--no-config is refused for `tole serve`, `tole acp` and `tole mcp`: they run \
             without a human, so the owner's user config (sandbox, approvals, secret release) \
             always applies; remove the flag, or change the config files (issue #855)"
                .into(),
        );
    }
    if let (false, Some(what)) = (ctx.tty, &ctx.user_protects) {
        return Err(format!(
            "--no-config needs a terminal (stdin and stderr) because the user config sets \
             {what}, which it would drop; run it yourself from a terminal, or remove the \
             flag, or change the user config (issue #867)"
        ));
    }
    Ok(())
}
