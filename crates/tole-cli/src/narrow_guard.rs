//! Under an agent session, a flag or an environment variable may only NARROW
//! the owner's policy lists (#865).
//!
//! The resolved lists (`allow`, `trust`, the hook lists) follow
//! `flag > env > config`, and a higher layer REPLACES the whole list below it.
//! So a `tole run --allow '*'` that a script started by `run_command` or
//! `job_start` runs would replace the owner's `allow` from the user config,
//! `--on-turnend x` would drop the owner's stop gate, `TOLE_TRUST=all` the
//! owner's trust presets. This guard refuses that, for the keys the USER config
//! actually sets:
//!
//! - `allow`: every entry must be one of the user's entries (exact text), and
//!   every deny pattern (`!x`) of the user must be kept (a deny only narrows;
//!   the flag may add its own);
//! - `trust`: every preset must be one of the user's;
//! - `on_pretool`, `on_posttool`, `on_turnend`: the list must contain every hook
//!   of the user's (a flag may add hooks, never drop one);
//! - `plan_mode`: a flag can only turn it on (`--plan-mode`; there is no way to
//!   turn it off from the command line or the environment), so nothing here
//!   can loosen it and no refusal path exists for it.
//!
//! WHO IT APPLIES TO: a process that carries `TOLE_UNDER_SESSION` and is not
//! `serve`, `acp` or `mcp`. `TOLE_UNDER_SESSION` is set by `run_command` and
//! `job_start` on everything THEY start (`session_guard::mark`, their only
//! callers) and by nothing else, so a tole that is a script's descendant has it,
//! while a child tole itself starts (`agent_start`, a delegated child) does not
//! carry it of its own: its allow list is enforced in the parent (`list_covers`
//! against the parent's own scope, which may legitimately be wider than the user
//! config after an owner's `--allow`), so comparing it with the user config would
//! refuse a legitimate child, and it is exempt for lacking the marker. BUT a
//! child inherits the marker when its PARENT is itself marked (`agent_start` and
//! delegation scrub secrets only, so a marked process's children carry
//! `TOLE_UNDER_SESSION`): a child in a chain that already contains a
//! script-started tole is guarded too, and if its flags are glob-covered by the
//! parent but not exact entries of the user config (a script runs
//! `tole run --allow 'read_*'` and its model calls `agent_start` with
//! `allow=["read_file"]`) it is refused. That fails safe and only happens in
//! chains that already contain a marked process. The child
//! variables (`TOLE_AGENT_DEPTH` and the like) are NOT an exemption: they are
//! inherited by every process a child's `run_command` starts, so a script
//! running at depth 1 carries both and is guarded. The unattended faces are
//! started by the owner with their own flags and are exempt. An owner at a
//! terminal has no marker and is unchanged.
//!
//! WITHOUT THE MARKER (#867): the marker is an environment variable a script
//! can strip, so the guard also applies, marker or not, when the process has no
//! terminal (stdin AND stderr, the `--no-sandbox` rule) AND the user config sets
//! `[sandbox]` or `[secrets]` (something worth protecting; a user config that sets
//! neither leaves owner scripts and CI exactly as before). A tole that tole
//! itself started (it carries the child variables, `TOLE_AGENT_DEPTH` and the
//! like, and has no terminal either) is exempt on this path, for the reason
//! above: its scope is enforced in the parent. An owner at a terminal is
//! unchanged. Same limit: a deliberate pty, a forged child variable or a cleared
//! environment gets past it; the sandbox is the boundary.
//!
//! WHAT IT CHECKS: flags and environment only. The project config and `--config`
//! are not inputs here: they pass the owner's trust gate (`tole config trust`).
//! NOT COVERED: `--profile` (a profile's `allow` replaces the allow list when no
//! `--allow` flag is given, and a user config that sets a key only under a
//! profile is unconstrained here), `--yes` (auto-approve), the MCP server flags
//! and `--workspace`. Profiles live in the user config and are an owner choice;
//! the rest are separate surfaces.
//!
//! WHAT IT IS NOT: a boundary. It is keyed on the same environment marker as
//! every #684 guard (and #867): a process that clears its environment (a copied
//! binary run with `env -i`), forges a depth marker, or runs under a pty with no
//! marker is not stopped. The boundary is the command sandbox, which masks the
//! data dir (`[sandbox.consumers] run_command = "required"`).

use crate::config::Config;
use tole_core::child_env;

/// What the host knows about this run.
#[derive(Debug, Clone, Copy)]
pub struct Context {
    /// `TOLE_UNDER_SESSION` is set (non-blank): the process descends from a
    /// `run_command` or `job_start`, directly or through a marked parent's
    /// `agent_start` or delegated child (which inherit it).
    pub session_marker: bool,
    /// The subcommand is `serve`, `acp` or `mcp`.
    pub exempt_face: bool,
    /// stdin and stderr are both terminals.
    pub tty: bool,
    /// A child variable of a tole that tole itself started is present
    /// (`TOLE_AGENT_DEPTH`, `TOLE_AGENT_ID`, the delegation variables). Only
    /// used on the no-terminal path; it never exempts a marked process.
    pub child_variables: bool,
}

impl Context {
    /// Reads the markers from `env`.
    pub fn from_env(env: &dyn Fn(&str) -> Option<String>, exempt_face: bool, tty: bool) -> Self {
        let set = |k: &str| env(k).is_some_and(|v| !v.trim().is_empty());
        Context {
            session_marker: set(child_env::UNDER_SESSION),
            exempt_face,
            tty,
            child_variables: [
                child_env::DEPTH,
                child_env::AGENT_ID,
                child_env::DELEGATION_LOG,
                child_env::DELEGATION_NODE,
                child_env::DELEGATION_REPORT,
            ]
            .iter()
            .any(|k| set(k)),
        }
    }

    /// Whether the guard applies: a marked process (not on the faces), or an
    /// unmarked one with no terminal that is not a child tole itself started,
    /// when `protected` (the user config sets something worth protecting).
    fn applies(&self, protected: bool) -> bool {
        !self.exempt_face
            && (self.session_marker || (!self.tty && !self.child_variables && protected))
    }
}

/// The policy lists a process was given by flag or environment.
#[derive(Debug, Default, Clone)]
pub struct Inputs {
    pub allow: Vec<String>,
    /// `--trust`, else `TOLE_TRUST` (the effective input, flag first).
    pub trust: Vec<String>,
    pub on_pretool: Vec<String>,
    pub on_posttool: Vec<String>,
    pub on_turnend: Vec<String>,
}

impl Inputs {
    /// From the resolved flags and the environment.
    pub fn from_flags(
        flags: &crate::config_apply::Flags,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Self {
        let trust = if flags.trust.is_empty() {
            env("TOLE_TRUST")
                .map(|v| crate::config_apply::split_env_list(&v))
                .unwrap_or_default()
        } else {
            flags.trust.clone()
        };
        Inputs {
            allow: flags.allow.clone(),
            trust,
            on_pretool: flags.on_pretool.clone(),
            on_posttool: flags.on_posttool.clone(),
            on_turnend: flags.on_turnend.clone(),
        }
    }
}

fn is_deny(p: &str) -> bool {
    p.starts_with(tole_core::approval::DENY_PREFIX)
}

fn shown(v: &[String]) -> String {
    format!("[{}]", v.join(", "))
}

const WAY_OUT: &str = "an agent session may only narrow the owner's policy; change the user \
                       config yourself, or run this from a terminal (issue #865)";

/// Decides one run. `user` is the USER config (not the layered one), `None`
/// when there is none. `Ok(())`: nothing to refuse. A refusal names the key,
/// the user-config value and the way out.
pub fn check(user: Option<&Config>, input: &Inputs, ctx: &Context) -> Result<(), String> {
    let protected = user.is_some_and(|u| crate::no_config_guard::protected_keys(u).is_some());
    let Some(user) = user.filter(|_| ctx.applies(protected)) else {
        return Ok(());
    };
    // allow: non-deny entries a subset, every user deny kept.
    if let Some(u) = &user.allow {
        let extra: Vec<&String> = input
            .allow
            .iter()
            .filter(|p| !is_deny(p) && !u.contains(p))
            .collect();
        if !extra.is_empty() {
            return Err(format!(
                "--allow {extra:?} is not in the user config's allow {}: {WAY_OUT}",
                shown(u)
            ));
        }
        if !input.allow.is_empty() {
            let dropped: Vec<&String> = u
                .iter()
                .filter(|p| is_deny(p) && !input.allow.contains(p))
                .collect();
            if !dropped.is_empty() {
                return Err(format!(
                    "--allow replaces the user config's allow {} and drops its deny \
                     pattern(s) {dropped:?}: {WAY_OUT}",
                    shown(u)
                ));
            }
        }
    }
    // trust: presets a subset.
    if let Some(u) = &user.trust {
        let extra: Vec<&String> = input.trust.iter().filter(|p| !u.contains(p)).collect();
        if !extra.is_empty() {
            return Err(format!(
                "--trust / TOLE_TRUST {extra:?} is not in the user config's trust {}: {WAY_OUT}",
                shown(u)
            ));
        }
    }
    // hooks: a superset of the user's list.
    for (key, flag, user_list) in [
        ("on_pretool", &input.on_pretool, &user.on_pretool),
        ("on_posttool", &input.on_posttool, &user.on_posttool),
        ("on_turnend", &input.on_turnend, &user.on_turnend),
    ] {
        let (Some(u), false) = (user_list, flag.is_empty()) else {
            continue;
        };
        let dropped: Vec<&String> = u.iter().filter(|h| !flag.contains(h)).collect();
        if !dropped.is_empty() {
            return Err(format!(
                "--{} replaces the user config's {key} {} and drops {dropped:?}: {WAY_OUT}",
                key.replace('_', "-"),
                shown(u)
            ));
        }
    }
    Ok(())
}
