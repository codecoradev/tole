//! The owner's path allow-list of auto mode (#995): `docs/**/*.md`.
//!
//! Matched per segment, unlike the tool-name globs of `tole_core::approval`,
//! whose `*` also crosses `/`: `docs/*.md` must not reach `docs/a/b.md`.

use tole_core::approval::glob_match;

/// Is `p` a pattern the owner may list? Relative, no `..` and no hidden segment,
/// and anchored: the first segment is a plain name, so no entry means "any file".
pub fn check_pattern(p: &str) -> Result<(), String> {
    if p.is_empty() || p.len() > 256 {
        return Err("must be 1 to 256 bytes".into());
    }
    if p.contains(['\\', ':']) || p.chars().any(super::judge::is_hidden) {
        return Err("holds a character a workspace path pattern cannot have".into());
    }
    let parts: Vec<&str> = p.split('/').collect();
    if parts.iter().any(|s| s.is_empty() || s.starts_with('.')) {
        return Err("must be a relative path without `.`, `..`, hidden or empty segments".into());
    }
    if parts[0].contains(['*', '?']) {
        return Err("must start with a plain file or folder name, not a wildcard".into());
    }
    if parts.iter().filter(|s| **s == "**").count() > 2 {
        return Err("may hold at most two `**` segments".into());
    }
    if parts.iter().any(|s| *s != "**" && s.contains("**")) {
        return Err("`**` must be a whole segment".into());
    }
    Ok(())
}

/// Does `pattern` cover the workspace-relative `target`? `**` is zero or more
/// whole segments; `*` and `?` stay inside one. Case sensitive.
pub fn matches(pattern: &str, target: &str) -> bool {
    fn go(p: &[&str], t: &[&str]) -> bool {
        match (p.split_first(), t.split_first()) {
            (None, None) => true,
            (Some((&"**", rest)), _) => (0..=t.len()).any(|n| go(rest, &t[n..])),
            (Some((a, p)), Some((b, t))) => glob_match(a, b) && go(p, t),
            _ => false,
        }
    }
    let (p, t): (Vec<&str>, Vec<&str>) =
        (pattern.split('/').collect(), target.split('/').collect());
    check_pattern(pattern).is_ok() && go(&p, &t)
}
