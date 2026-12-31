//! Trust presets (issue #159): the single source of truth for what a
//! preset name expands to, shared by the `--trust` flag and the
//! `.tole/config.toml` loader so both reject exactly the same names.

use anyhow::Result;

/// Trust presets (issue #159): one word for "auto-allow the fleet's own
/// ecosystem tools". Pure sugar — the expanded patterns feed the SAME
/// AllowlistApprover machinery as `--allow`, so enforcement (and the
/// Destructive-never-allowed invariant) is unchanged. `internal` covers
/// the probe-gated native integrations (uteke_*, cora_search) plus the
/// cora MCP auto-preset surface (mcp_cora_*), `verify_package` and
/// `agent_poll` (Write since #300; exact name, so `agent_start` still
/// prompts); it deliberately excludes the write-capable native tools
/// (write_file/edit_file/run_command/git/gh/job_start), which keep prompting
/// (#1545: `job_*` allowed `job_start`, which runs any command).
///
/// `workspace` (#437) is `read_only` plus `write_file` / `edit_file`
/// through the path guard ([`tole_core::approval::WORKSPACE_GUARD`]). The
/// file tools are jailed to the workspace root (`--workspace`, else the
/// cwd; canonicalized, so `../` and symlinks cannot escape), and the guard
/// keeps dot-paths (`.git/hooks`, `.envrc`, `.vscode/`, `.tole/`, ...),
/// build / task files (`build.rs`, `Makefile`, `package.json`, ...) and
/// scripts prompting, since a later tool may execute those. Ordinary
/// source files stay writable and the user may later run them: the preset
/// is for a workspace whose results the user reviews, not a sandbox.
/// `delete_file` (Destructive) and `run_command` keep prompting;
/// [`check_workspace_root`] requires an explicit workspace and refuses a
/// home or filesystem root.
pub const TRUST_PRESETS: &[(&str, &[&str])] = &[
    // `routine` (#1490): the routine-Write class, ON by default on the
    // interactive faces AT A TERMINAL (see [`tty_trust`]; `trust = ["none"]`
    // turns it off, `--trust routine` adds it to a headless face). The `git`
    // tool has no push and redacts its output; the file tools keep the path
    // guard; `run_command` is ONLY the exact argv lines below, with no
    // trailing `*`: every flag is a way out (`--config`, `--manifest-path`,
    // `--target-dir`, `-- <path>`), so an extra argument prompts. NOT here,
    // on purpose: any `run_command:git ...` (`--output=` writes a file,
    // `--no-index` reads one; use the `git` tool), `cora ...` (free-form
    // arguments), `gh` (its per-call `repo` could post to any repository),
    // `job_*` (`job_start` runs any command), `delete_file` (Destructive: no
    // pattern reaches it), and any shell, interpreter or network program.
    (
        "routine",
        &[
            "git",
            "todo_write",
            "write_file@workspace",
            "edit_file@workspace",
            "run_command:cargo build",
            "run_command:cargo build --workspace",
            "run_command:cargo test",
            "run_command:cargo test --workspace",
            "run_command:cargo check",
            "run_command:cargo check --workspace",
            "run_command:cargo clippy",
            "run_command:cargo clippy --workspace --all-targets",
            "run_command:cargo fmt",
            "run_command:cargo fmt --all",
        ],
    ),
    (
        "internal",
        &[
            "uteke_*",
            "cora_search",
            "mcp_cora_*",
            "verify_package",
            "agent_poll",
            "tole_session_*",
            "todo_write",
        ],
    ),
    (
        "read_only",
        &[
            "read_file",
            "verify_package",
            "uteke_recall",
            "cora_search",
            "tole_session_status",
            "tole_session_list",
            "job_poll",
        ],
    ),
    (
        "workspace",
        &[
            "read_file",
            "verify_package",
            "uteke_recall",
            "cora_search",
            "tole_session_status",
            "tole_session_list",
            "job_poll",
            "write_file@workspace",
            "edit_file@workspace",
        ],
    ),
];

/// Expand `--trust` preset names into extra allow patterns. Unknown
/// preset names are a hard error — a typo silently narrowing trust would
/// be worse than failing. `none`/empty → no extra patterns.
pub fn expand_trust(presets: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for p in presets {
        if p.eq_ignore_ascii_case("none") {
            continue;
        }
        let found = TRUST_PRESETS
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(p))
            .map(|(_, patterns)| patterns);
        let Some(patterns) = found else {
            let names: Vec<&str> = TRUST_PRESETS.iter().map(|(n, _)| *n).collect();
            anyhow::bail!(
                "unknown trust preset {p:?} — available: {}",
                names.join(", ")
            );
        };
        out.extend(patterns.iter().map(|s| s.to_string()));
    }
    Ok(out)
}

/// [`tty_trust_for`] for this process: `routine` only when stdin AND stdout are
/// terminals (the TUI always is; `run`, `chat` and `resume` are only when a human
/// runs them in one, never from CI, a pipe or `</dev/null`).
pub fn tty_trust(names: &[String], extra: &[String]) -> Vec<String> {
    use std::io::IsTerminal;
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    tty_trust_for(names, extra, terminal)
}

/// The trust patterns of the INTERACTIVE faces (run, chat, resume, tui): what
/// `--trust` / `trust` / `TOLE_TRUST` expanded to, plus the built-in `routine`
/// preset (#1490) unless the owner's list holds `none` AND only when
/// `terminal` is true: the caller says whether a human is at a real terminal
/// (stdin and stdout are ttys, or the face is the TUI). A run without one (CI,
/// `</dev/null`, `--prompt-file -`, a pipe) gets exactly what it asked for, so
/// nothing is allowed silently. Headless faces (mission, serve, mcp, cron)
/// keep an explicit list and never call this.
pub fn tty_trust_for(names: &[String], extra: &[String], terminal: bool) -> Vec<String> {
    let mut out = extra.to_vec();
    if terminal && !names.iter().any(|n| n.eq_ignore_ascii_case("none")) {
        let routine = expand_trust(&["routine".to_string()]).unwrap_or_default();
        out.extend(routine.into_iter().filter(|p| !extra.contains(p)));
    }
    out
}

/// The list a child agent, a delegated child or an agent-made cron job inherits
/// (#1547): `allow` without `implicit`, the tail [`tty_trust_for`] appended on
/// its own (what follows the owner's `extra`). Those defaults are for a human
/// watching the terminal, and a child runs detached. The owner's entries, every
/// deny and an explicit `--trust routine` (then `implicit` is empty) stay. A
/// list that does not end with `implicit` (a face that never added it) is kept.
pub fn child_allows(allow: &[String], implicit: &[String]) -> Vec<String> {
    match allow.len().checked_sub(implicit.len()) {
        Some(keep) if allow.ends_with(implicit) => allow[..keep].to_vec(),
        _ => allow.to_vec(),
    }
}

/// The `workspace` preset (#437) needs an EXPLICIT workspace (`--workspace`
/// or the config `workspace` key), never the implicit cwd, which is usually
/// a whole repository; and it is refused when that root is the user's home
/// or a filesystem root. `presets` are the effective preset names, `root`
/// the explicit workspace (`None` = not given), `home` the user's home.
pub fn check_workspace_root(
    presets: &[String],
    root: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
) -> Result<()> {
    if !presets.iter().any(|p| p.eq_ignore_ascii_case("workspace")) {
        return Ok(());
    }
    let Some(root) = root else {
        anyhow::bail!(
            "--trust workspace needs an explicit workspace: pass --workspace <dir> \
             (or set `workspace` in the config) for the directory it may write to"
        );
    };
    let canon = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let root = canon(root);
    let is_home = home.is_some_and(|h| canon(h) == root);
    if root.parent().is_none() || is_home {
        anyhow::bail!(
            "--trust workspace refuses the workspace {}: it is your home or a filesystem \
             root; pass --workspace <project dir>",
            root.display()
        );
    }
    Ok(())
}
