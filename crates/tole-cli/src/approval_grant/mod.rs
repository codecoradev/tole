//! "Always allow this tool" (#1490): which allow pattern the prompt's `a` answer
//! saves, and the sink that saves it into the USER config. Never offered for
//! `Destructive`; the pattern is derived by code from the request, never from
//! text the model wrote, and the prompt shows it before the human answers.

mod edit;

use std::path::PathBuf;

use tole_core::approval::{deny_program, pattern_allows, ToolRequest, COMMAND_WRAPPERS};
use tole_core::tool::Risk;

use crate::approver::{GrantSink, Offer};

pub use edit::{add_allow, Saved};

/// Programs `run_command` may be granted "always" for: dev tools whose first
/// argument is a subcommand. Everything else (wrappers, interpreters, network,
/// deletion, package managers of the system) gets no offer; the owner can still
/// write the pattern by hand. A convenience filter, not a security boundary.
const PROGRAMS: &[&str] = &[
    "cargo", "rustc", "rustfmt", "git", "cora", "npm", "pnpm", "yarn", "make", "cmake", "go",
    "pytest", "tsc", "eslint", "prettier", "ruff", "mypy", "black", "gradle", "mvn", "dotnet",
    "ls", "cat", "head", "tail", "wc", "grep", "rg", "sort", "uniq", "diff", "stat", "which",
];

/// Subcommands that publish, rewrite history or log in, never offered.
const NEVER_SUB: &[(&str, &[&str])] = &[
    (
        "git",
        &[
            "push",
            "reset",
            "clean",
            "rebase",
            "filter-branch",
            "update-ref",
            "reflog",
            "gc",
            "config",
            "restore",
            "checkout",
            "remote",
            "submodule",
            "credential",
            "daemon",
        ],
    ),
    (
        "cargo",
        &[
            "install",
            "uninstall",
            "publish",
            "login",
            "owner",
            "yank",
            "run",
        ],
    ),
    (
        "npm",
        &[
            "publish",
            "login",
            "adduser",
            "owner",
            "unpublish",
            "deprecate",
            "access",
            "token",
            "exec",
        ],
    ),
    ("pnpm", &["publish", "login", "dlx", "exec"]),
    ("yarn", &["publish", "login", "dlx", "exec"]),
];

fn word(s: &str, prog: bool) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'_' | b'-')
                || (prog && matches!(b, b'+' | b'.'))
        })
}

/// The pattern the "always" answer would save for this request, or `None`:
/// nothing is offered for a tier other than `Write`, a name with glob or
/// odd characters, a `run_command` outside [`PROGRAMS`], or a pattern that
/// would not even cover this call.
pub fn grant_pattern(req: &ToolRequest<'_>) -> Option<String> {
    if req.risk != Risk::Write {
        return None;
    }
    let tool = req.tool;
    if tool.is_empty()
        || tool.len() > 128
        || !tool
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        return None;
    }
    let pattern = match tool {
        "run_command" => command_pattern(req)?,
        "write_file" | "edit_file" => format!("{tool}{}", tole_core::approval::WORKSPACE_GUARD),
        _ => tool.to_string(),
    };
    pattern_allows(&pattern, req).then_some(pattern)
}

fn command_pattern(req: &ToolRequest<'_>) -> Option<String> {
    let argv =
        tole_core::run_command::RunCommandTool::split_argv(req.input.get("command")?.as_str()?)
            .ok()?;
    let prog = argv.first()?;
    let name = deny_program(prog);
    if !word(prog, true)
        || name != *prog
        || COMMAND_WRAPPERS.contains(&name.as_str())
        || !PROGRAMS.contains(&name.as_str())
    {
        return None;
    }
    match argv.get(1) {
        None => Some(format!("run_command:{prog}")),
        Some(sub)
            if word(sub, false)
                && !NEVER_SUB
                    .iter()
                    .any(|(p, subs)| *p == name && subs.contains(&sub.as_str())) =>
        {
            Some(format!("run_command:{prog} {sub} *"))
        }
        Some(_) => None,
    }
}

/// Saves "always" answers into the user config: the selected profile's
/// `allow`, or the top-level `allow` when no profile is selected.
pub struct UserConfigGrants {
    path: PathBuf,
    profile: Option<String>,
}

impl UserConfigGrants {
    /// `None` where saving is not possible or not allowed: no user config
    /// location, or a process an agent session started (#684).
    pub fn for_session() -> Option<Self> {
        crate::owner_only::refuse_under_session("always allow").ok()?;
        Some(Self {
            path: crate::config::user_config_path()?,
            profile: crate::config_apply::profile_name(),
        })
    }

    pub fn at(path: PathBuf, profile: Option<String>) -> Self {
        Self { path, profile }
    }
}

impl GrantSink for UserConfigGrants {
    fn offer(&self, req: &ToolRequest<'_>) -> Option<Offer> {
        let saves_to = match &self.profile {
            Some(p) => format!("profile `{p}` in {}", self.path.display()),
            None => format!("`allow` in {}", self.path.display()),
        };
        grant_pattern(req).map(|pattern| Offer { pattern, saves_to })
    }

    fn persist(&self, pattern: &str) -> Result<String, String> {
        match add_allow(&self.path, self.profile.as_deref(), pattern)
            .map_err(|e| format!("{e:#}"))?
        {
            Saved::Added => Ok(format!("saved `{pattern}` to {}", self.path.display())),
            Saved::AlreadyThere => Ok(format!(
                "`{pattern}` was already in {}",
                self.path.display()
            )),
        }
    }
}
