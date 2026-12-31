//! The hint for `--allow gh git 'git_*'` (#1538). `--allow` takes one pattern
//! per flag, so the second word is parsed as the goal or prompt and clap then
//! complains about a later one ("the subcommand 'git_*' cannot be used
//! with ..."). Parsing is unchanged and nothing runs: this only adds a line to
//! the error, on every command that has `--allow`.

use clap::error::{ContextKind, ContextValue, Error, ErrorKind};

/// Tool names without a `_` that a launcher writes in an allow list. Any other
/// plain word may be the goal, so it is never taken for a pattern.
const PLAIN_TOOLS: [&str; 3] = ["git", "gh", "gitea"];
const MAX_PATTERN: usize = 64;

/// Print `e` the way clap does, add the hint when it applies, and exit with
/// clap's own code (2 for a usage error, 0 for `--help`).
pub fn exit(e: Error) -> ! {
    let _ = e.print();
    let argv: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if let Some(h) = hint(&e, &argv) {
        eprintln!("\n{h}");
    }
    std::process::exit(e.exit_code())
}

/// The hint for a parse error caused by bare words after an `--allow X` pair.
pub fn hint(e: &Error, argv: &[String]) -> Option<String> {
    if !about_a_bare_word(e) {
        return None;
    }
    let patterns = bare_patterns(argv)?;
    let flags: Vec<String> = patterns.iter().map(|p| format!("--allow '{p}'")).collect();
    Some(format!(
        "hint: --allow takes one pattern per flag, so repeat it for each: {}",
        flags.join(" ")
    ))
}

/// Is the error about a positional word (or the subcommand one was taken for)?
/// An unknown or conflicting `--flag` is some other mistake, unless it
/// conflicts with the word (`--goal-file g.md --allow gh git`).
fn about_a_bare_word(e: &Error) -> bool {
    let word = |s: &String| !s.starts_with('-');
    let conflicts_with_word = match e.get(ContextKind::PriorArg) {
        Some(ContextValue::String(s)) => word(s),
        Some(ContextValue::Strings(v)) => v.iter().any(word),
        _ => false,
    };
    matches!(
        e.kind(),
        ErrorKind::UnknownArgument | ErrorKind::InvalidSubcommand | ErrorKind::ArgumentConflict
    ) && (conflicts_with_word
        || [ContextKind::InvalidArg, ContextKind::InvalidSubcommand]
            .iter()
            .any(|k| matches!(e.get(*k), Some(ContextValue::String(s)) if word(s))))
}

/// The first `--allow X` followed by bare tool patterns: `X` and those words.
/// The words end at the first one that does not look like a tool pattern, so
/// goal or prompt text is not shown; a one-word `fix_tests` cannot be told apart.
fn bare_patterns(argv: &[String]) -> Option<Vec<&str>> {
    let end = argv.iter().position(|a| a == "--").unwrap_or(argv.len());
    let argv = &argv[..end];
    argv.iter().enumerate().find_map(|(i, a)| {
        let (first, rest) = match a.strip_prefix("--allow=") {
            Some(v) => (v, i + 1),
            None if a == "--allow" => (argv.get(i + 1)?.as_str(), i + 2),
            None => return None,
        };
        let words = argv.get(rest..)?.iter().map(String::as_str);
        let extra: Vec<&str> = words.take_while(|w| is_pattern(w)).collect();
        (is_clean(first) && !extra.is_empty()).then(|| [vec![first], extra].concat())
    })
}

/// Only the characters of a tool-name glob (`!` denies, `@workspace` guards),
/// so an echoed word holds no space, quote or control character.
fn is_clean(w: &str) -> bool {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '*' | '?' | '!' | '@');
    !w.is_empty() && w.len() <= MAX_PATTERN && w.chars().all(ok)
}

fn is_pattern(w: &str) -> bool {
    is_clean(w) && (w.contains(['_', '*']) || PLAIN_TOOLS.contains(&w))
}
