//! "Always allow this tool" (#1490): which allow pattern the prompt's `a` answer
//! saves, and the sink that saves it into the USER config. Never offered for
//! `Destructive`; the pattern is derived by code from the request, never from
//! text the model wrote, and the prompt shows it before the human answers.

mod edit;

use std::path::PathBuf;

#[cfg(feature = "shell-tools")]
use tole_core::approval::{deny_program, COMMAND_WRAPPERS};
use tole_core::approval::{pattern_allows, ToolRequest};
use tole_core::tool::Risk;

use crate::approver::{GrantSink, Offer};

pub use edit::{add_allow, Saved};

/// Programs a `run_command` "always" may name (exact argv only): `cargo` and
/// read-only viewers. No `git` (the `git` tool covers it, with redaction), no
/// `diff`, `uniq`, `rustfmt` or `cora` (they can write or take free-form paths). A convenience
/// filter on top of the exact-argv rule: wrappers, shells, interpreters,
/// network tools, runners (`npm run`, `make`, `go run`) and deleters are not
/// here, so they get no offer; the owner can still write a pattern by hand.
#[cfg(feature = "shell-tools")]
const PROGRAMS: &[&str] = &[
    "cargo", "ls", "cat", "head", "tail", "wc", "grep", "rg", "stat", "which",
];

/// Subcommands that publish, rewrite history, fetch, run other programs or log
/// in: an extra refusal on top of the exact-argv rule.
#[cfg(feature = "shell-tools")]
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
            "bisect",
            "pull",
            "fetch",
            "clone",
            "am",
            "apply",
            "merge",
            "cherry-pick",
            "revert",
            "worktree",
            "hook",
            "difftool",
            "mergetool",
            "instaweb",
            "svn",
            "fast-import",
            "archive",
            "bundle",
            "send-email",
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
            "bench",
            "miri",
        ],
    ),
];

/// Arguments (or the part before `=`) that make a read-only looking command
/// write a file, read outside the workspace, load configuration or run another
/// program. Refused even inside an exact argv.
#[cfg(feature = "shell-tools")]
const NEVER_ARG: &[&str] = &[
    "-c",
    "-o",
    "--output",
    "--output-file",
    "--no-index",
    "--config",
    "--manifest-path",
    "--target-dir",
    "--exec",
    "--pre",
    "--pre-glob",
    "--ext-diff",
    "--textconv",
    "--upload-pack",
    "--exec-path",
    "--git-dir",
    "--work-tree",
    "--open-files-in-pager",
    "--features-path",
    "--extcmd",
    "--runner",
    "-Z",
    "--unstable-options",
    "--list-files",
    "--hostname-bin",
    "--output-directory",
    "--file",
    "--from-file",
    "--ignore-file",
    "-f",
    "-O",
    "--fix",
    "--allow-dirty",
    "--allow-staged",
    "--allow-no-vcs",
];

/// The only `cargo` subcommands an "always" is offered for (a positive list:
/// `add`, `update`, `fetch`, `vendor`, `fix`, `clean`, `new`, `init`, `package`,
/// `remove`, `install`, `run`, `publish` and the rest get no offer). The other
/// programs in [`PROGRAMS`] take no subcommand.
#[cfg(feature = "shell-tools")]
const CARGO_SUBS: &[&str] = &[
    "build", "check", "test", "clippy", "fmt", "doc", "tree", "metadata",
];

/// Letters that make a short-option group dangerous wherever they sit in it
/// (`-ofoo`, `-Ocmd`, `-ffile`, `-cX`): refused anywhere in a `-xyz` group.
#[cfg(feature = "shell-tools")]
const NEVER_SHORT: &[u8] = b"cfoOZ";

#[cfg(feature = "shell-tools")]
fn word(s: &str, prog: bool) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'_' | b'-')
                || (prog && matches!(b, b'+' | b'.'))
        })
}

/// An argument an exact-argv pattern can carry unchanged: printable, no glob
/// characters, no quotes or spaces (so the pattern splits back into the same
/// argv), no `/` anywhere (so no path at all), not `..`, not on [`NEVER_ARG`].
#[cfg(feature = "shell-tools")]
fn plain_arg(a: &str) -> bool {
    let head = a.split_once('=').map_or(a, |(h, _)| h);
    !a.is_empty()
        && a.len() <= 200
        && a.bytes().all(|b| {
            b.is_ascii_graphic()
                && !matches!(
                    b,
                    b'*' | b'?'
                        | b'['
                        | b']'
                        | b'\\'
                        | b'"'
                        | b'\''
                        | b'`'
                        | b'~'
                        | b'$'
                        | b';'
                        | b'|'
                        | b'&'
                        | b'<'
                        | b'>'
                        | b'('
                        | b')'
                        | b'{'
                        | b'}'
                        | b'!'
                        | b'#'
                )
        })
        && !a.contains('/')
        && !(a.starts_with('-')
            && !a.starts_with("--")
            && a.bytes().skip(1).any(|b| NEVER_SHORT.contains(&b)))
        && !a.split(['/', '=', ':']).any(|c| c == "..")
        && !NEVER_ARG.contains(&head)
        && !a.starts_with("--config")
}

/// The pattern the "always" answer would save for this request, or `None`.
/// A positive list, not a denylist:
/// - `todo_write` and `git` (the dedicated tool: no push, redacted output):
///   the tool name;
/// - `write_file` / `edit_file`: `<tool>@workspace`, which still prompts for
///   guarded paths (build files, CI, hooks, `.git`);
/// - `run_command`: EXACTLY the argv the prompt shows, no wildcard, and only
///   for a bare program name from [`PROGRAMS`];
/// - every other tool (`job_start`, `gh`, `delegate`, `cron_create`,
///   `read_file_raw`, MCP tools, ...): no offer. The owner can still write the
///   pattern by hand.
///
/// Never for a tier other than `Write`, and only when the pattern really
/// covers this very call.
pub fn grant_pattern(req: &ToolRequest<'_>) -> Option<String> {
    if req.risk != Risk::Write {
        return None;
    }
    let pattern = match req.tool {
        "todo_write" | "git" => req.tool.to_string(),
        "write_file" | "edit_file" => {
            format!("{}{}", req.tool, tole_core::approval::WORKSPACE_GUARD)
        }
        #[cfg(feature = "shell-tools")]
        "run_command" => command_pattern(req)?,
        _ => return None,
    };
    // A long pattern is not offered: the prompt must show all of it.
    (pattern.len() <= 150 && pattern_allows(&pattern, req)).then_some(pattern)
}

#[cfg(feature = "shell-tools")]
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
        || argv.len() > 12
        || !argv[1..].iter().all(|a| plain_arg(a))
    {
        return None;
    }
    if name == "cargo"
        && !argv
            .get(1)
            .is_some_and(|s| CARGO_SUBS.contains(&s.as_str()))
    {
        return None;
    }
    if let Some(sub) = argv.get(1) {
        if sub.starts_with('-') && name == "git" {
            // `git -c`, `git -C dir`, `git --exec-path`: options before the subcommand.
            return None;
        }
        if word(sub, false)
            && NEVER_SUB
                .iter()
                .any(|(p, subs)| *p == name && subs.contains(&sub.as_str()))
        {
            return None;
        }
    }
    let pattern = format!(
        "{}{}",
        tole_core::approval::COMMAND_PATTERN_PREFIX,
        argv.join(" ")
    );
    // It must split back into exactly this argv, with no open `*` tail.
    let back = tole_core::run_command::RunCommandTool::split_argv(
        pattern.strip_prefix(tole_core::approval::COMMAND_PATTERN_PREFIX)?,
    )
    .ok()?;
    (back == argv).then_some(pattern)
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
