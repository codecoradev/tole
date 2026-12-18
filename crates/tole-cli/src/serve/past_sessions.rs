//! `GET /sessions/index` (#572): the past sessions of this server's own
//! workspace, newest first, as metadata only.
//!
//! What it never does: take a path from the request (the directory is the
//! server's own sessions directory), return transcript text (no prompt,
//! tool output or preview: only the operator's session name, counts and
//! times), or fail the whole list for one bad file (a torn, unreadable,
//! oversized or out-of-workspace file is skipped).
//!
//! The cost is bounded whatever the directory holds: at most
//! [`Limits::max_scan`] directory entries are read (names and `stat` only,
//! no file is opened to order the list), at most one page of files is
//! opened and replayed, never more than [`Limits::max_opens`] per request,
//! none over [`Limits::max_file_bytes`], and at most
//! [`Limits::max_bytes`] bytes in total per request.

use std::path::Path;

use serde_json::{json, Value};
use tole_core::storage::{is_valid_session_id, JsonlStorage, Storage};

/// Default and maximum page size.
pub const DEFAULT_LIMIT: usize = 50;
pub const MAX_LIMIT: usize = 100;

/// The per-request ceilings (a struct so tests can shrink them).
#[derive(Clone, Copy)]
pub struct Limits {
    /// Directory entries examined.
    pub max_scan: usize,
    /// Session files opened.
    pub max_opens: usize,
    /// A session file larger than this is skipped, never replayed.
    pub max_file_bytes: u64,
    /// Total bytes replayed.
    pub max_bytes: u64,
}

pub const LIMITS: Limits = Limits {
    max_scan: 10_000,
    max_opens: 200,
    max_file_bytes: 16 * 1024 * 1024,
    max_bytes: 64 * 1024 * 1024,
};

/// One candidate: a `<valid id>.jsonl` regular file and its mtime (ms).
struct Cand {
    id: String,
    mtime: u64,
}

/// `(mtime, id)` cursor text: `<mtime_ms>.<id>`; `None` when malformed.
fn parse_cursor(s: &str) -> Option<(u64, String)> {
    let (t, id) = s.split_once('.')?;
    if t.is_empty() || t.len() > 20 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !is_valid_session_id(id) {
        return None;
    }
    Some((t.parse().ok()?, id.to_string()))
}

fn param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(name).and_then(|v| v.strip_prefix('=')))
}

/// Answer `GET /sessions/index?limit=&cursor=`.
///
/// `dir` is the server's sessions directory and `jailed` says it lies inside
/// the workspace by construction (the default `<workspace>/.tole/sessions`);
/// with an operator `--sessions-dir` it may be shared, so each session's
/// recorded folder must lie inside `workspace_root`. `live` maps a session id
/// to its busy flag when it is live in this process.
pub fn list(
    workspace_root: &Path,
    dir: &Path,
    jailed: bool,
    query: &str,
    limits: Limits,
    live: &dyn Fn(&str) -> Option<bool>,
) -> (u16, Value) {
    let limit = match param(query, "limit") {
        None | Some("") => DEFAULT_LIMIT,
        Some(v) => match v.parse::<usize>() {
            Ok(n) if n >= 1 => n.min(MAX_LIMIT),
            _ => return (400, json!({"error": "limit must be a positive integer"})),
        },
    };
    let cursor = match param(query, "cursor") {
        None | Some("") => None,
        Some(c) => match parse_cursor(c) {
            Some(k) => Some(k),
            None => return (400, json!({"error": "malformed cursor"})),
        },
    };

    // Names and stat only: bounded by `max_scan` entries.
    let mut cands: Vec<Cand> = Vec::new();
    let mut scan_truncated = false;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for (n, ent) in rd.enumerate() {
            if n >= limits.max_scan {
                scan_truncated = true;
                break;
            }
            let Ok(ent) = ent else { continue };
            let name = ent.file_name().to_string_lossy().to_string();
            let Some(id) = name.strip_suffix(".jsonl") else {
                continue;
            };
            if !is_valid_session_id(id) {
                continue;
            }
            let Ok(md) = std::fs::symlink_metadata(ent.path()) else {
                continue;
            };
            if !md.is_file() {
                continue;
            }
            let mtime = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            cands.push(Cand {
                id: id.to_string(),
                mtime,
            });
        }
    }
    // Newest first, id as the tie-break: a total order the cursor can resume.
    cands.sort_by(|a, b| b.mtime.cmp(&a.mtime).then_with(|| a.id.cmp(&b.id)));
    let start = match &cursor {
        None => 0,
        // the list is (mtime desc, id asc): skip everything up to the cursor
        Some((t, id)) => cands
            .partition_point(|c| c.mtime > *t || (c.mtime == *t && c.id.as_str() <= id.as_str())),
    };

    let mut out: Vec<Value> = Vec::new();
    let (mut opens, mut bytes, mut skipped) = (0usize, 0u64, 0usize);
    let mut last_key: Option<String> = None;
    let mut exhausted = true;
    for c in &cands[start.min(cands.len())..] {
        if out.len() >= limit || opens >= limits.max_opens {
            exhausted = false;
            break;
        }
        let path = dir.join(format!("{}.jsonl", c.id));
        let size = std::fs::symlink_metadata(&path).map_or(u64::MAX, |m| m.len());
        if size > limits.max_file_bytes {
            skipped += 1;
            last_key = Some(format!("{}.{}", c.mtime, c.id));
            continue;
        }
        if bytes.saturating_add(size) > limits.max_bytes {
            exhausted = false;
            break;
        }
        opens += 1;
        bytes += size;
        last_key = Some(format!("{}.{}", c.mtime, c.id));
        let Ok(s) = JsonlStorage::open_read_only(&path) else {
            skipped += 1;
            continue;
        };
        let cwd = s.cwd();
        // Sessions opened by serve record no cwd: in the workspace's own
        // directory their folder is that workspace; in a shared
        // `--sessions-dir` an unknown folder cannot be shown to be inside
        // the workspace, so the session is left out.
        let folder = if cwd.is_empty() {
            jailed.then(|| workspace_root.display().to_string())
        } else {
            let p = Path::new(cwd);
            let p = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
            p.starts_with(workspace_root).then(|| cwd.to_string())
        };
        let Some(folder) = folder else {
            // another folder's session in a shared directory: never listed
            continue;
        };
        let busy = live(&c.id);
        out.push(json!({
            "id": c.id,
            "name": s.session_name(),
            "folder": folder,
            "lastActivity": c.mtime,
            "entries": s.entries().len(),
            "turns": tole_core::transcript::turn_count(s.entries()),
            "parent": s.forked_from().map(|f| f.session.clone()),
            "live": busy.is_some(),
            "busy": busy.unwrap_or(false),
        }));
    }
    let more = !exhausted;
    let next = if more { last_key } else { None };
    (
        200,
        json!({
            "sessions": out,
            "nextCursor": next,
            "skipped": skipped,
            "scanTruncated": scan_truncated,
        }),
    )
}

#[cfg(test)]
#[path = "../../tests/unit/past_sessions_tests.rs"]
mod tests;
