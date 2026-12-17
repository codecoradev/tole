//! `tole config onboard` and the first-run hint (#1490): explain what asks, and
//! offer to write the user config once. Nothing here blocks or writes unless a
//! person answered `y` (or passed `--yes` at a terminal-less run); an existing
//! file is never touched.

use std::io::{BufRead, Write};
use std::path::Path;

use anyhow::{anyhow, bail, Context};

/// The file `onboard` writes: the `routine` preset as the top-level `allow`.
/// The interactive faces have it built in; this makes it visible and editable,
/// and gives a mission, `serve` or cron run the same list.
pub fn default_config() -> String {
    let routine = crate::trust::expand_trust(&["routine".to_string()]).unwrap_or_default();
    let items: Vec<String> = routine
        .iter()
        .map(|p| format!("  {},", toml::Value::String(p.clone())))
        .collect();
    format!(
        "# Written by `tole config onboard`. Edit or delete it any time.\n\
         # `allow` never prompts for these. `!pattern` denies and wins; `delete_file`\n\
         # (Destructive) always asks, whatever this file says. Check: `tole config check`.\n\
         allow = [\n{}\n]\n",
        items.join("\n")
    )
}

fn explanation(path: &Path) -> String {
    format!(
        "tole asks before every tool call that changes something (a write, a command, git).\n\
         Built in, on run, chat, resume and the TUI, it does NOT ask for: the git tool (no push),\n\
         todo_write, file writes that pass the workspace guard, cargo build/test/check/clippy/fmt,\n\
         read-only git and cora commands. A mission, serve or cron run asks for everything unless\n\
         an allow list says otherwise. delete_file always asks; no file, flag or answer changes that.\n\
         At a prompt, `a` saves that tool to the user config. This writes {} with the list above\n\
         as `allow` (also for mission, serve and cron). Edit or delete it any time.",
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
    "tole: no user config yet. `tole config onboard` shows what asks and writes one (once); \
     any file at the user config path silences this"
}

/// The first-run check of run, chat and the TUI: one line on stderr when the
/// user config is plainly absent. Never writes, never reads input.
pub fn first_run_hint() {
    if let Some(p) = crate::config::user_config_path() {
        if matches!(crate::config::user_config_present(&p), Ok(false)) {
            eprintln!("{}", hint());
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
