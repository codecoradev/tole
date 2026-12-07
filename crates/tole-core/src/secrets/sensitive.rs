//! Sensitive files (#598 part b, design `secrets-integrations-design.md` §4):
//! files whose content is a secret by convention: `.env*`, `*.pem`, `id_*`,
//! `.npmrc`, `.netrc`, `*.key` (file name, case-insensitive), plus (#683)
//! `*.env`, `*.env.*`, `credentials`, `.git-credentials`, `.pgpass`,
//! `.htpasswd`, `.pypirc`, `.dockercfg`, `.docker/config.json`, `*.p12`,
//! `*.pfx`, `*.jks`, `*.keystore`, `*.tfvars`, `kubeconfig` and
//! `secrets.y*ml`, and any name matching the configured `sensitive_files`
//! globs (see [`set_extra`]).
//!
//! Every tool that returns file bytes shows such a file redacted:
//! `read_file` returns `KEY=«redacted»` lines (a key file one marker), the
//! `git` tool hides the hunks of a sensitive file in a diff, and
//! `cora_search` hides the text of a hit in one. A verbatim read is the
//! separate `read_file_raw` tool, `Risk::Write`, so it needs approval (or an
//! explicit `--allow read_file_raw`).
//!
//! A path counts when the name it was asked by OR its resolved real path
//! (symlinks followed) matches, so `notes.txt -> .env` is sensitive.
//!
//! A hard link is invisible to a name rule (#703): `notes.txt` linked to
//! `.env` is the same file under an innocuous name, and no path says so. On
//! Unix `read_file` therefore withholds a regular file with more than one
//! link ([`has_other_names`]) and points at `read_file_raw`, without looking
//! at any other name (no directory scan; one `nlink` read from the metadata
//! it already has). Elsewhere the check never fires.

use serde_json::Value;
use std::path::Path;
use std::sync::RwLock;

/// What a hidden value (or a whole key file) becomes.
pub const REDACTED: &str = "«redacted»";

/// Extra name globs from the config (#683): lowercase, `*` wildcards only.
static EXTRA: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Sets the process's extra sensitive-name globs (the host does this once,
/// from the layered config: the user layer's list plus the project layer's,
/// which can only add).
pub fn set_extra(globs: Vec<String>) {
    if let Ok(mut g) = EXTRA.write() {
        *g = globs.iter().map(|g| g.to_ascii_lowercase()).collect();
    }
}

/// Whether `name` matches `glob` (`*` is any run of characters, the rest is
/// literal). Both are expected lowercase.
pub fn glob_match(glob: &str, name: &str) -> bool {
    let parts: Vec<&str> = glob.split('*').collect();
    if parts.len() == 1 {
        return glob == name;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if name.len() < first.len() + last.len() || !name.starts_with(first) || !name.ends_with(last) {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for mid in &parts[1..parts.len() - 1] {
        match rest.find(mid) {
            Some(i) => rest = &rest[i + mid.len()..],
            None => return false,
        }
    }
    true
}

/// The built-in sensitive name globs (lowercase, `*` wildcards), the single
/// source for [`is_sensitive_name`] and for what `tole doctor` lists. The
/// `.docker/config.json` rule is by path, see [`BUILTIN_PATH_RULES`].
pub const BUILTIN_NAME_GLOBS: &[&str] = &[
    ".env*",
    "*.env",
    "*.env.*",
    "*.pem",
    "*.key",
    "*.p12",
    "*.pfx",
    "*.jks",
    "*.keystore",
    "id_*",
    ".npmrc",
    ".netrc",
    "credentials",
    ".git-credentials",
    ".pgpass",
    ".htpasswd",
    ".pypirc",
    ".dockercfg",
    "kubeconfig",
    "*.tfvars",
    "secrets.y*ml",
];

/// Built-in sensitive rules that match a path rather than a bare name.
pub const BUILTIN_PATH_RULES: &[&str] = &[".docker/config.json"];

/// Every built-in rule as shown to the user (`tole doctor`).
pub fn builtin_rules() -> Vec<&'static str> {
    BUILTIN_NAME_GLOBS
        .iter()
        .chain(BUILTIN_PATH_RULES)
        .copied()
        .collect()
}

/// Whether a file NAME is sensitive (case-insensitive).
pub fn is_sensitive_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    BUILTIN_NAME_GLOBS.iter().any(|g| glob_match(g, &n))
        || EXTRA
            .read()
            .is_ok_and(|g| g.iter().any(|p| glob_match(p, &n)))
}

/// Whether a file at `p` is sensitive: its name, or `config.json` directly
/// under a `.docker` directory (it holds registry auth).
fn is_sensitive_file(p: &Path) -> bool {
    let name = file_name(p);
    is_sensitive_name(name)
        || (name.eq_ignore_ascii_case("config.json")
            && p.parent()
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
                .is_some_and(|d| d.eq_ignore_ascii_case(".docker")))
}

/// Key material: shown as one marker, never line by line.
fn is_key_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".pem", ".key", ".p12", ".pfx", ".jks", ".keystore"]
        .iter()
        .any(|e| n.ends_with(e))
        || n.starts_with("id_")
}

fn file_name(p: &Path) -> &str {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

/// Whether reading `requested` (the name it was asked by), whose real path
/// is `real`, is sensitive: either name matches.
pub fn is_sensitive_path(requested: &Path, real: &Path) -> bool {
    is_sensitive_file(requested) || is_sensitive_file(real)
}

/// Whether the regular file behind `meta` has more than one hard link, so
/// it may be a sensitive file under another name (#703). Unix only: on
/// other targets the link count is not available and this is always false.
pub fn has_other_names(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        meta.is_file() && meta.nlink() > 1
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// The redacted view of a sensitive file's content. A key file (either
/// name) is one marker; anything else keeps its line structure: blank lines
/// stay, `KEY=value` becomes `KEY=«redacted»`, every other line (comments
/// included, they may hold a value) becomes the marker alone.
pub fn redact_content(requested: &Path, real: &Path, content: &str) -> String {
    if is_key_name(file_name(requested)) || is_key_name(file_name(real)) {
        return REDACTED.to_string();
    }
    let mut out = String::with_capacity(content.len().min(64 * 1024));
    for line in content.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let eol = &line[body.len()..];
        if body.trim().is_empty() {
            out.push_str(body);
        } else if let Some(i) = body.find('=') {
            out.push_str(body[..i].trim_end());
            out.push('=');
            out.push_str(REDACTED);
        } else {
            out.push_str(REDACTED);
        }
        out.push_str(eol);
    }
    out
}

/// A unified diff with every hunk line of a sensitive file replaced by its
/// `+`/`-`/` ` marker plus [`REDACTED`] (file headers and hunk ranges stay,
/// the text after a hunk range goes).
pub fn redact_diff(diff: &str) -> String {
    let mut out = String::with_capacity(diff.len());
    let mut hidden = false;
    let mut in_hunk = false;
    for line in diff.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let eol = &line[body.len()..];
        if let Some(rest) = body.strip_prefix("diff --git ") {
            hidden = rest.split_whitespace().any(|t| {
                let t = t
                    .strip_prefix("a/")
                    .or_else(|| t.strip_prefix("b/"))
                    .unwrap_or(t);
                is_sensitive_file(Path::new(t.trim_matches('"')))
            });
            in_hunk = false;
            out.push_str(line);
            continue;
        }
        if !hidden {
            out.push_str(line);
            continue;
        }
        if let Some(ranges) = body.strip_prefix("@@") {
            in_hunk = true;
            // `@@ -1,2 +1,2 @@ <a line of the file>`: keep only the ranges.
            match ranges.find("@@") {
                Some(i) => out.push_str(&body[..i + 4]),
                None => out.push_str(body),
            }
        } else if in_hunk && body.starts_with(['+', '-', ' ']) {
            out.push_str(&body[..1]);
            out.push_str(REDACTED);
        } else if in_hunk && !body.starts_with('\\') {
            out.push_str(REDACTED);
        } else {
            out.push_str(body);
        }
        out.push_str(eol);
    }
    out
}

/// Keys of a search hit that name its file.
const PATH_KEYS: [&str; 5] = ["file", "path", "file_path", "filename", "location"];

/// Hides the text of every JSON object that names a sensitive file in one
/// of [`PATH_KEYS`] (a `path:line` value counts): each of its other string
/// fields, at any depth, becomes [`REDACTED`].
pub fn redact_hits(v: &mut Value) {
    match v {
        Value::Array(items) => items.iter_mut().for_each(redact_hits),
        Value::Object(map) => {
            let names_sensitive = PATH_KEYS.iter().any(|k| {
                map.get(*k).and_then(Value::as_str).is_some_and(|p| {
                    let p = p.split(':').next().unwrap_or(p);
                    is_sensitive_file(Path::new(p))
                })
            });
            for (k, val) in map.iter_mut() {
                if names_sensitive && !PATH_KEYS.contains(&k.as_str()) {
                    hide_strings(val);
                } else {
                    redact_hits(val);
                }
            }
        }
        _ => {}
    }
}

fn hide_strings(v: &mut Value) {
    match v {
        Value::String(s) => *s = REDACTED.to_string(),
        Value::Array(items) => items.iter_mut().for_each(hide_strings),
        Value::Object(map) => map.values_mut().for_each(hide_strings),
        _ => {}
    }
}
