//! The startup gates of a subcommand: how the config gate treats it, which
//! sandbox-flag class it is in, and what the command line supplied for the
//! config-applied keys.

use crate::cli_actions::DiscussAction;
use crate::{Cli, Command};

/// `(unattended, starts no server)` of a subcommand, for the sandbox flags
/// (#750): `serve`, `acp` and the MCP stdio server never have a human;
/// `cron`, `hook`, `pack` and `sandbox` start no MCP server.
pub(crate) fn sandbox_flag_class(cmd: &Command) -> (bool, bool) {
    #[allow(unused_mut)]
    let mut class = (false, matches!(cmd, Command::Sandbox { .. }));
    // `tole plugin add|approve` probes and approves servers: never under a
    // run flag.
    #[cfg(feature = "mcp")]
    {
        class.1 |= matches!(cmd, Command::Plugin { .. });
    }
    #[cfg(feature = "shell-tools")]
    {
        class.0 |= matches!(cmd, Command::Serve { .. } | Command::Acp { .. });
        class.1 |= matches!(
            cmd,
            Command::Cron { .. } | Command::Hook { .. } | Command::Pack { .. }
        );
    }
    #[cfg(all(feature = "mcp", feature = "shell-tools"))]
    {
        class.0 |= matches!(cmd, Command::Mcp { .. });
    }
    class
}

/// How the startup config gate treats a command (#208).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GatePolicy {
    /// `config`, `upgrade`, `setup`, `approvals`: no config is loaded.
    Skip,
    /// Interactive CLI commands: an untrusted config may be reviewed and
    /// approved at the terminal (still needs stdin AND stderr to be ttys).
    MayPrompt,
    /// Everything else (sessions/status, and the serve/acp/mcp protocol
    /// faces whose stdin/stdout are channels): fail closed, never ask.
    NoPrompt,
}

/// The subcommands that EXECUTE cron jobs in this process (`cron run`,
/// `cron tick`): they load the user layer (never the project config) although
/// `cron` is on the config skip list, because a job's agent run and script
/// must see the owner's policy (#863). The rest of `cron` only edits files and
/// keeps working when the config is broken.
pub(crate) fn runs_cron_jobs(cmd: &Command) -> bool {
    #[cfg(feature = "shell-tools")]
    if let Command::Cron { action } = cmd {
        use tole_cli::cron::CronAction as A;
        // No wildcard: a new `cron` subcommand must decide here whether it
        // executes jobs (and so needs the owner's policy) or only edits files.
        return match action {
            A::Run { .. } | A::Tick { .. } => true,
            A::Create { .. }
            | A::Edit { .. }
            | A::List
            | A::Status
            | A::Cancel { .. }
            | A::Pause { .. }
            | A::Resume { .. }
            | A::Remove { .. }
            | A::Runs { .. } => false,
        };
    }
    let _ = cmd;
    false
}

pub(crate) fn gate_policy(cmd: &Command) -> GatePolicy {
    match cmd {
        Command::Config { .. }
        | Command::Upgrade { .. }
        | Command::Setup { .. }
        | Command::Approvals { .. }
        | Command::Skills { .. }
        | Command::Curator { .. }
        | Command::Audit { .. }
        | Command::Delegation { .. }
        | Command::Sandbox { .. }
        | Command::Discuss {
            action: DiscussAction::List { .. } | DiscussAction::Show { .. },
        } => GatePolicy::Skip,
        #[cfg(feature = "shell-tools")]
        Command::Cron { .. } | Command::Hook { .. } | Command::Pack { .. } => GatePolicy::Skip,
        // `serve token ...` only edits the token file; the server itself keeps `NoPrompt`.
        #[cfg(feature = "shell-tools")]
        Command::Serve {
            action: Some(_), ..
        } => GatePolicy::Skip,
        Command::Webhook { .. } => GatePolicy::Skip,
        // `--prompt-file -` consumes stdin as the prompt: a question on
        // the same stream would eat prompt text.
        Command::Run { prompt_file, .. } if prompt_file.as_deref() == Some("-") => {
            GatePolicy::NoPrompt
        }
        // `mission status` replays a file, read-only: no prompt, no turn.
        Command::Mission {
            action: Some(_), ..
        } => GatePolicy::NoPrompt,
        Command::Run { .. }
        | Command::Chat { .. }
        | Command::Resume { .. }
        | Command::Mission { .. }
        | Command::Discuss { .. } => GatePolicy::MayPrompt,
        #[cfg(feature = "tui")]
        Command::Tui { .. } => GatePolicy::MayPrompt,
        _ => GatePolicy::NoPrompt,
    }
}

pub(crate) fn config_flags(cli: &Cli) -> tole_cli::config_apply::Flags {
    let mut f = tole_cli::config_apply::Flags {
        sessions_dir: cli.sessions_dir.clone(),
        workspace: cli.workspace.clone(),
        trust: cli.trust.clone(),
        on_pretool: cli.on_pretool.clone(),
        on_posttool: cli.on_posttool.clone(),
        on_turnend: cli.on_turnend.clone(),
        skill: cli.skill.clone(),
        plan_mode: cli.plan_mode,
        no_skills: cli.no_skills,
        compact_at: cli.compact_at,
        no_compaction: cli.no_compaction,
        reasoning_effort: cli.effort.clone(),
        ..Default::default()
    };
    #[cfg(feature = "shell-tools")]
    {
        f.memory = cli.memory.clone();
    }
    #[cfg(feature = "mcp")]
    {
        f.mcp_server = cli.mcp_server.clone();
        f.no_auto_mcp = cli.no_auto_mcp;
    }
    // Every subcommand with its own `--allow` feeds it here: the config
    // `allow` list is the fallback when THAT flag list is empty.
    match &cli.command {
        Command::Run {
            system,
            allow_patterns,
            ..
        }
        | Command::Chat {
            system,
            allow_patterns,
            ..
        } => {
            f.system = system.clone();
            f.allow = allow_patterns.clone();
        }
        Command::Resume { allow_patterns, .. } => f.allow = allow_patterns.clone(),
        #[cfg(feature = "tui")]
        Command::Tui { allow_patterns, .. } => f.allow = allow_patterns.clone(),
        Command::Mission {
            max_steps,
            max_minutes,
            max_tokens,
            verify,
            verify_timeout,
            allow_patterns,
            ..
        } => {
            f.max_steps = max_steps.map(|b| b.value);
            f.max_minutes = *max_minutes;
            f.max_tokens = max_tokens.map(|b| b.value);
            f.verify = verify.clone();
            f.verify_timeout = *verify_timeout;
            f.allow = allow_patterns.clone();
        }
        #[cfg(all(feature = "mcp", feature = "shell-tools"))]
        Command::Mcp { allow_patterns, .. } => f.allow = allow_patterns.clone(),
        #[cfg(feature = "shell-tools")]
        Command::Acp { allow_patterns, .. } | Command::Serve { allow_patterns, .. } => {
            f.allow = allow_patterns.clone()
        }
        _ => {}
    }
    f
}

/// Default reasoning effort for `tole mission` when `--effort`,
/// `TOLE_REASONING_EFFORT`, and config `reasoning_effort` are all unset
/// (#1474): bench round-3 saw 9.8K reasoning tokens in a single step dominate
/// completion tokens and wall time while correctness stays verified by
/// objective gates. Discussion, serve, and other subcommands keep the unset
/// default.
pub(crate) const MISSION_DEFAULT_EFFORT: &str = "low";

/// Process-wide default reasoning effort installed at startup: an explicit
/// flag, env, or config value always wins; an unset top-level `tole mission`
/// defaults to [`MISSION_DEFAULT_EFFORT`], while discussion participants and
/// delegated children launched via `tole mission` have no default of their
/// own (#1477): their effort comes from the `--effort` flag their parent's
/// delegate tool puts on their command line (#1481), or from their own
/// env/config, and stays unset when neither has one.
pub(crate) fn process_effort(
    cmd: &Command,
    settings: &tole_cli::config_apply::Settings,
) -> Option<String> {
    process_effort_with(cmd, settings, &tole_cli::config_apply::real_env)
}

pub(crate) fn process_effort_with(
    cmd: &Command,
    settings: &tole_cli::config_apply::Settings,
    env: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    settings
        .reasoning_effort
        .as_ref()
        .map(|e| e.value.clone())
        .or_else(|| {
            (matches!(cmd, Command::Mission { .. }) && !tole_cli::spawned::may_plan(env))
                .then(|| MISSION_DEFAULT_EFFORT.into())
        })
}

/// #846: the table behind the `--sandbox` / `--no-sandbox` refusals. The
/// end-to-end tests have no terminal, so they cannot tell this
/// classification from "no terminal"; this pins it per subcommand:
/// `(unattended, starts no server)`.
#[cfg(test)]
#[path = "../tests/unit/gate_sandbox_flag_class_tests.rs"]
mod sandbox_flag_class_tests;
