//! Wire types for remote UI clients (#524, part of the UI epic #523).
//!
//! One place defines the JSON a graphical client reads from `tole serve`,
//! so the desktop, Flutter and web clients (and their code generators)
//! have a single source of truth. Nothing here is a second storage
//! format: an entry on the wire is exactly the [`Entry`] the append-only
//! JSONL log holds, so a client replays what `tole resume` replays.
//!
//! This first piece is the paginated transcript read. Resume-by-id and the
//! SSE event stream follow in their own changes.

use serde::Serialize;
use tole_core::entry::Entry;
use tole_core::storage::{JsonlStorage, Storage, StorageError};

/// The version of the serve wire contract (#1043), reported by `GET /health`
/// next to the binary version so a client can refuse a serve it does not fit.
/// Raised only for a change a client written against the previous number
/// cannot handle; adding a route or a field does not raise it.
pub const SERVE_PROTOCOL_VERSION: u32 = 1;

/// Entries returned when the client gives no `limit`.
pub const ENTRIES_DEFAULT_LIMIT: usize = 100;
/// Hard ceiling on `limit`.
pub const ENTRIES_MAX_LIMIT: usize = 500;
/// Soft byte budget for one page's serialized entries. Tool results can be
/// large, so a page stops adding entries once it passes this (it always
/// carries at least one, so a single huge entry cannot wedge pagination).
pub const ENTRIES_BYTE_BUDGET: usize = 1024 * 1024;

/// `GET /sessions/{id}/entries?after=<seq>&limit=<n>`.
///
/// Page through with `after = nextAfter` while `hasMore` is true.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EntriesPage {
    /// The session id.
    pub id: String,
    /// Entries with `seq > after`, in log order.
    pub entries: Vec<Entry>,
    /// Pass this as `after` to read the next page: the `seq` of the last
    /// entry returned, or the request's `after` when none were.
    pub next_after: u64,
    /// More entries exist past `nextAfter`.
    pub has_more: bool,
    /// `seq` of the newest entry in the log when it was read (0 if empty).
    pub last_seq: u64,
}

/// Why an entries request was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum EntriesError {
    /// `after` / `limit` is not a non-negative integer, or `limit` is 0.
    BadQuery(String),
    /// The session file (or its directory) no longer exists, for example
    /// because it was removed while the session was live (#915). A defined
    /// answer (`404`), not the raw OS error of a failed read.
    Missing,
    /// The session file could not be read for another reason.
    Read(String),
}

/// Parse the `after` and `limit` query parameters (`None` = absent).
pub fn parse_entries_query(
    after: Option<&str>,
    limit: Option<&str>,
) -> Result<(u64, usize), EntriesError> {
    let after = match after {
        None => 0,
        Some(a) => a
            .parse::<u64>()
            .map_err(|_| EntriesError::BadQuery("after must be a non-negative integer".into()))?,
    };
    let limit = match limit {
        None => ENTRIES_DEFAULT_LIMIT,
        Some(l) => {
            let n = l
                .parse::<usize>()
                .map_err(|_| EntriesError::BadQuery("limit must be a positive integer".into()))?;
            if n == 0 {
                return Err(EntriesError::BadQuery("limit must be at least 1".into()));
            }
            n.min(ENTRIES_MAX_LIMIT)
        }
    };
    Ok((after, limit))
}

/// Read one page of a session's transcript from its JSONL file.
///
/// Reads the FILE (replayed read-only, a torn tail is skipped and never
/// truncated), not the live storage handle: a running turn holds that
/// handle's lock for its whole duration, and a transcript read must work
/// while a turn is in flight. Cost is a replay of the file per call.
pub fn entries_page(
    path: &std::path::Path,
    id: &str,
    after: u64,
    limit: usize,
) -> Result<EntriesPage, EntriesError> {
    let storage = JsonlStorage::open_read_only(path).map_err(|e| match e {
        StorageError::Io(io) if io.kind() == std::io::ErrorKind::NotFound => EntriesError::Missing,
        e => EntriesError::Read(e.to_string()),
    })?;
    Ok(page_of(id, storage.entries(), after, limit))
}

/// Pure pagination over an in-order entry slice (strictly increasing seq).
fn page_of(id: &str, all: &[Entry], after: u64, limit: usize) -> EntriesPage {
    let start = all.partition_point(|e| e.seq <= after);
    let mut entries = Vec::new();
    let mut bytes = 0usize;
    for e in &all[start..] {
        if entries.len() >= limit {
            break;
        }
        let size = serde_json::to_string(e).map(|s| s.len()).unwrap_or(0);
        if !entries.is_empty() && bytes + size > ENTRIES_BYTE_BUDGET {
            break;
        }
        bytes += size;
        entries.push(e.clone());
    }
    let next_after = entries.last().map(|e| e.seq).unwrap_or(after);
    let has_more = start + entries.len() < all.len();
    EntriesPage {
        id: id.to_string(),
        entries,
        next_after,
        has_more,
        last_seq: all.last().map(|e| e.seq).unwrap_or(0),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/serve_protocol_tests.rs"]
mod tests;
