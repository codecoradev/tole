//! The goal of `tole mission` (#1334): where it comes from (the argument,
//! `--goal-file`, or the session on a `--resume`) and the `--help` recipe (#1337).

use anyhow::{bail, Context, Result};
use std::io::{IsTerminal, Read};

/// The largest goal `--goal-file` accepts. The goal is pinned in the system
/// prompt of the session, so every request carries it: a bigger text belongs
/// in a file the model reads, with the goal pointing at it.
pub const MAX_GOAL_BYTES: usize = 64 * 1024;

/// Printed by `tole mission --help` after the options (#1337); checked
/// against `docs/mission-patterns.md` by `tests/mission_goal_unit.rs`.
pub const UNATTENDED_HELP: &str = "\
Unattended (background, CI, a script):
  With nobody to press y, a call that needs approval stops the mission as
  `stopped`. Start it with stdin at /dev/null, so a missing approval is a
  named stop (`turn settled: ApprovalRequired { name: ... }`), not a hang.
  `--trust workspace` does not cover todo_write, job_start, run_command or
  git (the tool is `git`, not `git_*`); add them:
    --allow todo_write --allow 'job_*' --allow run_command --allow git
  Always pass --verify with a command whose only success path is exit 0: a
  gate that always passes lets the model's own MISSION_COMPLETE through.
  A long goal can come from a file, `--goal-file <path>` (or `-` for stdin,
  which leaves nothing for an approval prompt to read).
  Continue with `tole mission --resume <id> --sessions-dir <dir>`: repeat
  --trust, --allow and --verify; the goal is read back from the session.
  Details: docs/mission-patterns.md";

// The fixed text `mission_prompt` (mission.rs) writes around the goal; the
// round trip is tested through the real binary (`tests/mission_goal_e2e.rs`).
const GOAL_OPEN: &str = "You are running an autonomous mission toward ONE goal:\n<goal>\n";
const GOAL_CLOSE: &str = "\n</goal>\n\nRules:\n- Maintain your plan with the todo_write";

/// The mission rule that asks for receipts (#1046, docs/receipts.md), given only
/// when `verify_quote` is registered: a prompt never names a tool that is not there.
pub fn receipt_rule(registry: &tole_core::tool::ToolRegistry) -> &'static str {
    if registry.get("verify_quote").is_none() {
        return "";
    }
    "- End each claim that cites a web page with `[quote | URL]`: the matched_quote and url of a \
     verify_quote call that returned full.\n"
}

/// An empty `goal` (a `--resume` that was not given one) becomes the goal of
/// the mission `id`, read back from its pinned prompt.
pub fn fill(goal: &mut String, id: &str, system_prompt: Option<&str>) -> Result<()> {
    if goal.is_empty() {
        *goal = recover(id, system_prompt)?;
    }
    Ok(())
}

/// The goal of the mission `id`, read back from the system prompt pinned in
/// its session header. The block closes at its LAST closing marker, so a goal
/// that itself holds `</goal>` (or a whole pasted prompt) comes back whole.
pub fn recover(id: &str, system_prompt: Option<&str>) -> Result<String> {
    let found = system_prompt.and_then(|p| {
        let start = p.find(GOAL_OPEN)? + GOAL_OPEN.len();
        let end = start + p[start..].rfind(GOAL_CLOSE)?;
        Some(p[start..end].to_string())
    });
    found.with_context(|| {
        format!(
            "cannot read the goal back from session {id}: its header has no mission \
             goal block (is it a mission session?); pass the goal or --goal-file"
        )
    })
}

/// The goal text of a `--goal-file`, from `reader`: at most [`MAX_GOAL_BYTES`],
/// UTF-8, not empty. A leading byte order mark and every trailing line break
/// are not part of it.
pub fn read_goal(reader: impl Read, what: &str) -> Result<String> {
    let mut buf = Vec::new();
    let mut limited = reader.take(MAX_GOAL_BYTES as u64 + 1);
    limited
        .read_to_end(&mut buf)
        .with_context(|| format!("reading the goal from {what}"))?;
    if buf.len() > MAX_GOAL_BYTES {
        bail!("the goal in {what} is larger than {MAX_GOAL_BYTES} bytes");
    }
    let text = String::from_utf8(buf)
        .map_err(|_| anyhow::anyhow!("the goal in {what} is not valid UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let text = text.trim_end_matches(['\n', '\r']);
    if text.trim().is_empty() {
        bail!("the goal in {what} is empty");
    }
    Ok(text.to_string())
}

/// The goal to run with: the argument, the `--goal-file` (`-` is stdin), or
/// an empty string for a `--resume` with neither, which reads it from the
/// session ([`recover`]).
pub fn resolve(goal: Option<String>, goal_file: Option<&str>, resume: bool) -> Result<String> {
    if goal_file == Some("-") && std::io::stdin().is_terminal() {
        eprintln!("reading the goal from stdin until end of file (Ctrl-D)");
    }
    resolve_from(goal, goal_file, resume, std::io::stdin())
}

/// [`resolve`] with the stdin to read a `-` from.
pub fn resolve_from(
    goal: Option<String>,
    goal_file: Option<&str>,
    resume: bool,
    stdin: impl Read,
) -> Result<String> {
    match (goal, goal_file) {
        (Some(_), Some(_)) => bail!("pass the goal as an argument or with --goal-file, not both"),
        (None, Some("-")) => read_goal(stdin, "stdin"),
        (None, Some(path)) => read_goal(open_regular(path)?, &format!("goal file {path}")),
        (Some(goal), None) if goal.trim().is_empty() && resume => {
            bail!("the goal is empty: pass a non-empty goal or omit it to read it back from the session")
        }
        (Some(goal), None) if goal.trim().is_empty() => bail!("the goal is empty"),
        (Some(goal), None) => Ok(goal),
        (None, None) if resume => Ok(String::new()),
        (None, None) => bail!(
            "a mission needs a goal: pass it as an argument or with --goal-file <path> \
             (a --resume reads it back from the session)"
        ),
    }
}

/// Opens `path` for reading and refuses what is not a regular file, on the
/// opened handle: a FIFO swapped in after a check would block a plain open,
/// so on unix the open does not wait (`O_NONBLOCK`; a regular file ignores it).
fn open_regular(path: &str) -> Result<std::fs::File> {
    let what = format!("goal file {path}");
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut opts, libc::O_NONBLOCK);
    let file = opts.open(path).with_context(|| format!("opening {what}"))?;
    let meta = file.metadata().with_context(|| format!("reading {what}"))?;
    if !meta.is_file() {
        bail!("{what} is not a regular file (use - to read stdin)");
    }
    Ok(file)
}
