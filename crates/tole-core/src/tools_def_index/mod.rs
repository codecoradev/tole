//! The `ToolDefIndex` seam (#875, phase 1 slice 1): which MCP tool
//! *definitions* a task sees, retrieved by meaning.
//!
//! Every configured server's tool descriptions today ride in the shared
//! context on every turn (design: `docs/mcp-tool-retrieval-design.md`
//! §1, §3). This module puts a seam between "which tools exist" and
//! "which tool definitions this task is shown", mirroring the sibling
//! `skills::index` (#590):
//!
//! - [`ToolDefIndex`]: `search(query, filter, k)`, `upsert`, `remove_server`.
//!   Adapter: [`LocalToolDefIndex`] (in-memory lexical match, the
//!   fallback without uteke).
//! - [`ToolDefCandidate`]: ids + score only — `server`, `tool`,
//!   `manifest_hash`. NEVER description or schema text: "the index
//!   returns ids; only the LOCKED manifest supplies bytes" (§4.2), so
//!   an index entry can never inject text into the prompt.
//!
//! The index is downstream of the plugin lock: `upsert` runs at
//! registration from the locked manifest only, the entry records the
//! `manifest_hash` it was built from, and any mismatch with the lock
//! discards the entry (rebuilt from the lock, §4.2). A stale or
//! tampered index can at worst *hide* a tool, never show unapproved
//! bytes.

use crate::plugin_lock::SnapshotTool;
use serde_json::{json, Value};
use std::sync::Arc;

/// Default top-K retrieved per task (design §3.3: K = 5 default, max 10).
pub const DEFAULT_RECALL_K: usize = 5;
/// Maximum top-K retrieved per task (design §3.3).
pub const MAX_RECALL_K: usize = 10;
/// Default similarity floor (the skills seam's default).
pub const DEFAULT_SIMILARITY_FLOOR: f32 = 0.35;
/// Query cap before any adapter sees the query (skills seam cap; tole
/// sends <= 1000, uteke caps at 2000).
pub const MAX_QUERY_CHARS: usize = 1000;

/// A tool the index returned for a query: ids + score only, no text.
/// `manifest_hash` is the lock entry's hash the entry was built from;
/// the caller re-checks it against the lock before loading anything.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDefCandidate {
    pub server: String,
    pub tool: String,
    pub manifest_hash: String,
    pub score: f32,
}

/// Filters applied by the index, besides meaning.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDefFilter {
    /// Similarity floor; candidates scoring below it are dropped.
    pub floor: f32,
}

impl Default for ToolDefFilter {
    fn default() -> Self {
        Self {
            floor: DEFAULT_SIMILARITY_FLOOR,
        }
    }
}

/// What the index stores about one tool: ids, the indexable text and
/// the `manifest_hash` it was built from — never the schema.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDefEntry {
    pub server: String,
    pub tool: String,
    /// The manifest tool's name + description + parameter names.
    pub text: String,
    /// `sha256:<hex>` of the lock entry's manifest the text came from.
    pub manifest_hash: String,
}

/// The seam. Adapters find tool ids; the caller resolves them against
/// the LOCKED manifest (§4.2). An id with no matching locked tool is
/// dropped.
pub trait ToolDefIndex: Send + Sync {
    /// Short label for notes and output (`local`, later `uteke`).
    fn label(&self) -> &'static str;
    /// Up to `k` candidates for `query`, best first, already filtered
    /// by `filter` (floor).
    fn search(
        &self,
        query: &str,
        filter: &ToolDefFilter,
        k: usize,
    ) -> Result<Vec<ToolDefCandidate>, String>;
    /// Create or update the entry for one tool, keyed by
    /// `(server, tool)`; an entry whose `manifest_hash` changed
    /// replaces the old one.
    fn upsert(&self, entry: &ToolDefEntry) -> Result<(), String>;
    /// A server lock change/revoke clears its entries.
    fn remove_server(&self, server: &str) -> Result<(), String>;
}

/// Validate and normalise a query before it reaches any index: trimmed,
/// non-empty, not flag-shaped (it becomes an argv element for uteke), and
/// capped at [`MAX_QUERY_CHARS`]. Same discipline as the skills seam.
pub fn clean_query(query: &str) -> Result<String, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("query must not be empty".into());
    }
    if q.starts_with('-') {
        return Err("query must not start with '-'".into());
    }
    Ok(q.chars().take(MAX_QUERY_CHARS).collect())
}

/// The in-memory local adapter: lexical overlap between the query's
/// words and a tool's `name + description + parameter names` (the
/// `text` given to `upsert`). The fallback without uteke. Unlike the
/// skills `LocalIndex` (whose lexical scores are not cosine and so skip
/// the floor), this adapter DOES apply the floor so a task with no
/// relevant tools gets zero definitions, not noise.
#[derive(Debug, Default)]
pub struct LocalToolDefIndex {
    entries: std::sync::RwLock<Vec<ToolDefEntry>>,
}

impl LocalToolDefIndex {
    pub fn new() -> Self {
        Self::default()
    }
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(str::to_lowercase)
        .collect()
}

impl ToolDefIndex for LocalToolDefIndex {
    fn label(&self) -> &'static str {
        "local"
    }

    fn search(
        &self,
        query: &str,
        filter: &ToolDefFilter,
        k: usize,
    ) -> Result<Vec<ToolDefCandidate>, String> {
        let q = clean_query(query)?;
        let mut qw = words(&q);
        qw.sort();
        qw.dedup();
        if qw.is_empty() || k == 0 {
            return Ok(Vec::new());
        }
        let entries = self
            .entries
            .read()
            .map_err(|_| "the local tool index is poisoned".to_string())?;
        let mut out: Vec<ToolDefCandidate> = entries
            .iter()
            .filter_map(|e| {
                let text = words(&e.text);
                let hits = qw.iter().filter(|w| text.contains(*w)).count();
                let score = hits as f32 / qw.len() as f32;
                (score >= filter.floor).then(|| ToolDefCandidate {
                    server: e.server.clone(),
                    tool: e.tool.clone(),
                    manifest_hash: e.manifest_hash.clone(),
                    score,
                })
            })
            .collect();
        out.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.tool.cmp(&b.tool))
                .then_with(|| a.server.cmp(&b.server))
        });
        out.truncate(k);
        Ok(out)
    }

    fn upsert(&self, entry: &ToolDefEntry) -> Result<(), String> {
        let mut entries = self
            .entries
            .write()
            .map_err(|_| "the local tool index is poisoned".to_string())?;
        match entries
            .iter_mut()
            .find(|e| e.server == entry.server && e.tool == entry.tool)
        {
            Some(slot) => *slot = entry.clone(),
            None => entries.push(entry.clone()),
        }
        Ok(())
    }

    fn remove_server(&self, server: &str) -> Result<(), String> {
        let mut entries = self
            .entries
            .write()
            .map_err(|_| "the local tool index is poisoned".to_string())?;
        entries.retain(|e| e.server != server);
        Ok(())
    }
}

/// The `search_tools` ReadOnly tool (design §4.3, the `skill_search`
/// pattern): candidates only — `server`, `tool`, `score` — never
/// description or schema text; the definitions still load from the
/// locked manifest (§4.2). Default k=5, max 10. Empty result = empty
/// expansion + one ledger note (the `notes` counter), never an error.
#[derive(Clone)]
pub struct SearchToolsTool {
    index: Arc<dyn ToolDefIndex>,
    filter: ToolDefFilter,
}

impl SearchToolsTool {
    pub fn new(index: Arc<dyn ToolDefIndex>, filter: ToolDefFilter) -> Self {
        Self { index, filter }
    }
}

impl crate::tool::Tool for SearchToolsTool {
    fn name(&self) -> &str {
        "search_tools"
    }

    fn risk(&self) -> crate::tool::Risk {
        crate::tool::Risk::ReadOnly
    }

    fn summary(&self) -> String {
        "Search the registered MCP tool definitions by meaning; returns server and tool names with a score; definitions load through the locked manifest.".into()
    }

    fn describe(&self, input: &Value) -> String {
        let q = input.get("query").and_then(Value::as_str).unwrap_or("?");
        format!("search tools ({}): {q:?}", self.index.label())
    }

    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "What the tool should help with" },
                "limit": { "type": "integer", "description": "Max results (default 5, max 10)" }
            },
            "required": ["query"]
        }))
    }

    fn execute(&self, input: Value) -> Result<Value, String> {
        let query = input
            .get("query")
            .and_then(Value::as_str)
            .ok_or_else(|| "input must be {\"query\": \"...\"}".to_string())?;
        let query = clean_query(query)?;
        let limit = input
            .get("limit")
            .and_then(Value::as_u64)
            .map_or(DEFAULT_RECALL_K, |n| n as usize)
            .clamp(1, MAX_RECALL_K);
        // An error from a bad query is the model's error; anything the
        // index itself fails on (poisoned, unavailable) is a warning:
        // empty expansion, never an error.
        let cands = match self.index.search(&query, &self.filter, limit) {
            Ok(c) => c,
            Err(e) => {
                return Ok(json!({
                    "index": self.index.label(),
                    "tools": [],
                    "note": format!("tool index unavailable: {e}")
                }))
            }
        };
        let tools: Vec<Value> = cands
            .iter()
            .map(|c| {
                json!({
                    "server": c.server,
                    "tool": c.tool,
                    "score": c.score,
                })
            })
            .collect();
        let note = (tools.is_empty()).then(|| {
            "no tool matched above the floor; use the roster stubs or a different query".to_string()
        });
        Ok(json!({
            "index": self.index.label(),
            "tools": tools,
            "note": note,
        }))
    }
}

/// The snapshot text of one tool (§3.2): name + description + the
/// parameter names of its stored input schema.
pub fn snapshot_text(t: &SnapshotTool) -> String {
    let mut text = format!("{} {}", t.name, t.description);
    if let Ok(v) = serde_json::from_str::<Value>(&t.schema) {
        if let Some(props) = v.get("properties").and_then(Value::as_object) {
            let names: Vec<&str> = props.keys().map(String::as_str).collect();
            if !names.is_empty() {
                text.push(' ');
                text.push_str(&names.join(" "));
            }
        }
    }
    text
}

/// Upsert every tool of a locked snapshot (§4.2 step 3): one entry per
/// tool, keyed `(server, tool)`, text = name + description + parameter
/// names, hash = the lock entry's `manifest_hash`. Never errors the
/// session: a failed upsert is reported as a warning string.
pub fn index_snapshot(
    index: &dyn ToolDefIndex,
    server: &str,
    tools: &[SnapshotTool],
    manifest_hash: &str,
) -> Result<(), String> {
    for t in tools {
        let entry = ToolDefEntry {
            server: server.into(),
            tool: t.name.clone(),
            text: snapshot_text(t),
            manifest_hash: manifest_hash.into(),
        };
        index.upsert(&entry)?;
    }
    Ok(())
}

/// Remove a server's entries on lock change or revoke (§4.2). Best
/// effort: a failure is a warning.
pub fn remove_server(index: &dyn ToolDefIndex, server: &str) -> Result<(), String> {
    index.remove_server(server)
}

use std::sync::Mutex;

/// The notes counter for `search_tools` empty-result ledger lines: one
/// note per empty result, surfaced as conversation-level entries only
/// (never by rewriting the prefix; see the phase-1 digest).
#[derive(Debug, Default)]
pub struct SearchNotes {
    empty: Mutex<u32>,
}

impl SearchNotes {
    pub fn new() -> Self {
        Self::default()
    }
    /// Record one empty-result search; returns the line the caller
    /// should surface, or `None` when nothing is empty yet.
    pub fn record_empty(&self) -> Option<String> {
        let mut n = self.empty.lock().unwrap_or_else(|e| e.into_inner());
        *n += 1;
        Some("tool search returned no candidate above the floor; definitions unchanged".into())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/tools_def_index_tests.rs"]
mod tests;
