//! `tole config onboard` and the first-run hint (#1490): explain what asks, and
//! offer to write a commented user-config template once (no key set). Nothing here blocks or writes unless a
//! person answered `y` (or passed `--yes` at a terminal-less run); an existing
//! file is never touched.

use std::io::{BufRead, Write};
use std::path::Path;

use anyhow::{anyhow, bail, Context};

/// The file `onboard` writes: comments only, no key. The built-in `routine`
/// defaults already apply at a terminal, and a key written here (`allow`,
/// `trust`) would apply to EVERY face, `serve`, `mission`, `mcp` and cron
/// included, which have no human to ask; so nothing is switched on by this file.
pub fn default_config() -> String {
    "# Written by `tole config onboard`. Edit or delete it any time; check it with\n\
     # `tole config check`. Every line below is a comment: this file changes nothing.\n\
     #\n\
     # At a terminal (the TUI; run, chat, resume with stdin and stdout on a terminal)\n\
     # tole already skips the prompt for the git tool, todo_write, file writes that pass\n\
     # the workspace guard and ten exact cargo lines (`tole config check` lists the state).\n\
     # Anything else asks; delete_file always asks, whatever this file says.\n\
     #\n\
     # Keys here apply to EVERY face, a mission, `serve`, `mcp` or cron run included:\n\
     # `allow = [\"git\"]`            never prompt for the git tool, everywhere\n\
     # `allow = [\"!write_file\"]`    deny a tool; a `!` pattern wins over every allow\n\
     # `trust = [\"none\"]`           turn the built-in defaults off at a terminal\n\
     # `--trust routine`             opt a headless run in (flag, not a key)\n\
     # At a prompt, `a` saves the offered pattern into this file's `allow`.\n"
        .to_string()
}

fn explanation(path: &Path) -> String {
    format!(
        "tole asks before every tool call that changes something (a write, a command, git).\n\
         At a terminal (the TUI; run, chat, resume with stdin and stdout on a terminal) it does\n\
         NOT ask for: the git tool (no push), todo_write, file writes that pass the workspace\n\
         guard, and ten exact cargo lines (build, test, check, clippy, fmt). Without a terminal,\n\
         and in mission, serve, mcp and cron, it asks for everything unless you opt in\n\
         (`--trust routine` or an allow list). delete_file always asks; nothing changes that.\n\
         At a prompt, `a` saves the offered pattern to the user config, for every face.\n\
         This writes {} as a commented template (no key is set), so the defaults stay\n\
         as they are; edit or delete it any time.",
        crate::config::one_line_path(path)
    )
}

/// `tole config onboard`: `Ok(true)` when the file was written. With no
/// terminal and no `--yes` it prints the hint and writes nothing.
pub fn onboard(
    path: &Path,
    tty: bool,
    yes: bool,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> anyhow::Result<bool> {
    crate::owner_only::refuse_under_session("tole config onboard").map_err(|e| anyhow!(e))?;
    if crate::config::user_config_present(path).map_err(|e| anyhow!(e))? {
        writeln!(
            out,
            "user config exists: {}; `tole config check` validates it",
            path.display()
        )?;
        return Ok(false);
    }
    if !tty && !yes {
        writeln!(out, "{}", hint())?;
        return Ok(false);
    }
    writeln!(out, "{}", explanation(path))?;
    if !yes {
        write!(out, "write it? [y/N] ")?;
        out.flush()?;
        let mut line = String::new();
        if matches!(input.read_line(&mut line), Ok(0) | Err(_))
            || !matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
        {
            writeln!(out, "nothing written")?;
            return Ok(false);
        }
    }
    write_new(path, &default_config())?;
    writeln!(
        out,
        "wrote {}; `tole config check` validates it",
        path.display()
    )?;
    Ok(true)
}

/// Creates `path` with `text` only when nothing is there (exclusive create,
/// mode 0600, synced); a failed write removes the partial file.
fn write_new(path: &Path, text: &str) -> anyhow::Result<()> {
    crate::config::parse(text, path).map_err(|e| anyhow!("{e}"))?;
    let dir = path
        .parent()
        .ok_or_else(|| anyhow!("no parent for {}", path.display()))?;
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    // Not in the middle of another tole's edit, which would replace this file.
    let _lock = crate::config::user_edit::UserConfigLock::acquire(path)?;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    let done = f.write_all(text.as_bytes()).and_then(|()| f.sync_all());
    if let Err(e) = done {
        drop(f);
        let _ = std::fs::remove_file(path);
        bail!("writing {}: {e}", path.display());
    }
    Ok(())
}

/// The one line a run prints while there is no user config.
pub fn hint() -> &'static str {
    "tole: no user config yet. `tole config onboard` shows what asks and writes a commented template (once); \
     any file at the user config path silences this"
}

/// The first-run check of `run`, `chat`, `resume` and the TUI (their entry
/// points call it; `mission`, `serve`, cron and delegated children never do):
/// one line on stderr when the user config is plainly absent, and only for a
/// human, i.e. stdin and stdout are terminals and no agent session started
/// this process. Never writes, never reads input.
pub fn first_run_hint() {
    use std::io::IsTerminal;
    let human = std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && crate::owner_only::refuse_under_session("first-run hint").is_ok();
    if human {
        if let Some(p) = crate::config::user_config_path() {
            if matches!(crate::config::user_config_present(&p), Ok(false)) {
                eprintln!("{}", hint());
            }
        }
    }
}

/// `tole config onboard [--yes]` against the real terminal and user config.
pub fn cli(yes: bool) -> anyhow::Result<()> {
    use std::io::IsTerminal;
    let path = crate::config::user_config_path()
        .ok_or_else(|| anyhow!("no user config location (set CODECORA_HOME or HOME)"))?;
    let tty = std::io::stdin().is_terminal();
    onboard(
        &path,
        tty,
        yes,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout(),
    )
    .map(|_| ())
}
