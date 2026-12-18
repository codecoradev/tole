//! The one edit "always allow" makes: add a pattern to an `allow` array of the
//! user config, by text, so comments and the rest of the file stay. The result
//! is parsed the way `tole` loads it and must equal the old config plus
//! exactly that pattern; otherwise nothing is written.

use std::path::Path;

use anyhow::{anyhow, bail};

use crate::config::{Config, ProfileConfig, MAX_CONFIG_BYTES};
use crate::pack::{config_edit::read_user_config, files::replace_config};

#[derive(Debug, PartialEq, Eq)]
pub enum Saved {
    Added,
    AlreadyThere,
}

fn quote(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

fn items(list: &[String]) -> String {
    list.iter().map(|s| quote(s)).collect::<Vec<_>>().join(", ")
}

/// Byte offsets of each line (start, text including its newline).
fn lines(text: &str) -> Vec<(usize, &str)> {
    let mut at = 0;
    text.split_inclusive('\n')
        .map(|l| {
            let s = at;
            at += l.len();
            (s, l)
        })
        .collect()
}

fn is_header(l: &str) -> bool {
    l.trim_start().starts_with('[')
}

/// Byte range of the key-value region to search: before the first table header
/// (top level), or between `[profiles.<name>]` and the next header.
fn region(text: &str, profile: Option<&str>) -> Option<(usize, usize, Option<usize>)> {
    let ls = lines(text);
    let first = ls
        .iter()
        .find(|(_, l)| is_header(l))
        .map_or(text.len(), |(s, _)| *s);
    let Some(name) = profile else {
        return Some((0, first, None));
    };
    let heads = [
        format!("[profiles.{name}]"),
        format!("[profiles.\"{name}\"]"),
    ];
    let i = ls.iter().position(|(_, l)| {
        let t = l.trim();
        let t = t.split('#').next().unwrap_or(t).trim_end();
        heads.iter().any(|h| h == t)
    })?;
    let start = ls[i].0 + ls[i].1.len();
    let end = ls[i + 1..]
        .iter()
        .find(|(_, l)| is_header(l))
        .map_or(text.len(), |(s, _)| *s);
    Some((start, end, Some(i)))
}

/// `[open, close, last_token_end, last_is_comma]` of the array whose `[` is at `open`.
fn array(text: &str, open: usize) -> Option<(usize, usize, Option<usize>, bool)> {
    let b = text.as_bytes();
    let (mut i, mut last, mut comma) = (open + 1, None, false);
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => {
                let q = b[i];
                i += 1;
                while i < b.len() && b[i] != q {
                    if q == b'"' && b[i] == b'\\' {
                        i += 1;
                    }
                    if b[i.min(b.len() - 1)] == b'\n' {
                        return None;
                    }
                    i += 1;
                }
                (last, comma) = (Some(i + 1), false);
            }
            b'#' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b',' => (last, comma) = (Some(i + 1), true),
            b']' => return Some((open, i, last, comma)),
            b'[' => return None,
            _ => {}
        }
        i += 1;
    }
    None
}

/// `text` with `add` put into the `allow` array of the region, or a new key.
fn edited(text: &str, profile: Option<&str>, add: &[String], seed: &[String]) -> String {
    let region = region(text, profile);
    if let Some((start, end, _)) = region {
        let body = &text[start..end];
        let found = lines(body).into_iter().find(|(_, l)| {
            let t = l.trim_start();
            t.strip_prefix("allow")
                .is_some_and(|r| r.trim_start().starts_with('='))
        });
        if let Some((off, l)) = found {
            let eq = start + off + l.find('=').unwrap_or(0);
            if let Some(open) = text[eq..].find('[').map(|p| eq + p) {
                if let Some((_, close, last, comma)) = array(text, open) {
                    let (at, new) = match last {
                        None => (open + 1, items(&[seed, add].concat())),
                        Some(p) if comma => (p, format!(" {},", items(add))),
                        Some(p) => (p, format!(", {}", items(add))),
                    };
                    let _ = close;
                    return format!("{}{new}{}", &text[..at], &text[at..]);
                }
            }
        }
    }
    let line = format!("allow = [{}]\n", items(&[seed, add].concat()));
    let nl = |t: &str| {
        if t.is_empty() || t.ends_with('\n') {
            ""
        } else {
            "\n"
        }
    };
    match (profile, region) {
        (Some(_), Some((_, _, Some(h)))) => {
            let ls = lines(text);
            let at = ls[h].0 + ls[h].1.len();
            let pre = if ls[h].1.ends_with('\n') { "" } else { "\n" };
            format!("{}{pre}{line}{}", &text[..at], &text[at..])
        }
        (Some(name), _) => format!(
            "{text}{}{}[profiles.{name}]\n{line}",
            nl(text),
            if text.is_empty() { "" } else { "\n" }
        ),
        (None, _) => {
            // Before the first header and the comment block that sits on it.
            let ls = lines(text);
            let mut at = ls.iter().position(|(_, l)| is_header(l));
            while let Some(i) = at.filter(|i| *i > 0 && ls[i - 1].1.trim_start().starts_with('#')) {
                at = Some(i - 1);
            }
            let at = at.map_or(text.len(), |i| ls[i].0);
            let (head, tail) = text.split_at(at);
            format!("{head}{}{line}{tail}", nl(head))
        }
    }
}

/// Adds `pattern` to the `allow` of `profile` (top-level `allow` when `None`) in
/// the user config at `path`, creating file, profile or key as needed.
pub fn add_allow(path: &Path, profile: Option<&str>, pattern: &str) -> anyhow::Result<Saved> {
    if pattern.is_empty() || !pattern.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        bail!("refusing to save the pattern {pattern:?}");
    }
    let old = read_user_config(path)?;
    let before = crate::config::parse(&old, path).map_err(|e| anyhow!("{e}"))?;
    let mut expect: Config = before.clone();
    let (current, seed): (Vec<String>, Vec<String>) = match profile {
        Some(n) => {
            let cur = before
                .profiles
                .as_ref()
                .and_then(|p| p.get(n))
                .and_then(|p| p.allow.clone())
                .unwrap_or_default();
            // A non-empty profile list replaces the top-level one, so seed from it.
            let seed = if cur.is_empty() {
                before.allow.clone().unwrap_or_default()
            } else {
                vec![]
            };
            (cur, seed)
        }
        None => (before.allow.clone().unwrap_or_default(), vec![]),
    };
    if current.iter().any(|p| p == pattern) {
        return Ok(Saved::AlreadyThere);
    }
    let add = [pattern.to_string()];
    let seed: Vec<String> = seed.into_iter().filter(|s| s != pattern).collect();
    let mut list = if current.is_empty() {
        seed.clone()
    } else {
        current
    };
    list.push(pattern.to_string());
    match profile {
        Some(n) => {
            let p: &mut ProfileConfig = expect
                .profiles
                .get_or_insert_with(Default::default)
                .entry(n.to_string())
                .or_default();
            p.allow = Some(list);
        }
        None => expect.allow = Some(list),
    }
    let new = edited(&old, profile, &add, &seed);
    if new.len() as u64 > MAX_CONFIG_BYTES {
        bail!(
            "the user config would pass the {} KiB limit tole loads",
            MAX_CONFIG_BYTES / 1024
        );
    }
    let after = crate::config::parse(&new, path).map_err(|e| anyhow!("{e}"))?;
    if after != expect {
        bail!(
            "could not edit {} safely; add {} to `allow` by hand",
            path.display(),
            quote(pattern)
        );
    }
    // Re-read right before the rename: an editor or another tole that changed
    // the file since we read it wins, nothing is overwritten. (A change in the
    // few microseconds between this check and the rename can still be lost:
    // there is no lock, and the edit is the owner's own interactive answer.)
    if read_user_config(path)? != old {
        bail!(
            "{} changed while it was being edited; nothing was written, answer `a` again",
            path.display()
        );
    }
    replace_config(path, &new)?;
    Ok(Saved::Added)
}
