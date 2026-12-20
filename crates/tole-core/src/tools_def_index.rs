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

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(server: &str, tool: &str, text: &str, hash: &str) -> ToolDefEntry {
        ToolDefEntry {
            server: server.into(),
            tool: tool.into(),
            text: text.into(),
            manifest_hash: hash.into(),
        }
    }

    fn index(entries: &[ToolDefEntry]) -> LocalToolDefIndex {
        let idx = LocalToolDefIndex::new();
        for e in entries {
            idx.upsert(e).unwrap();
        }
        idx
    }

    #[test]
    fn exact_name_query_returns_that_tool_first() {
        let idx = index(&[
            entry("srv", "read_file", "read file contents path", "h1"),
            entry("srv", "write_file", "write file contents path", "h1"),
            entry("srv", "search_web", "search the web", "h1"),
        ]);
        let out = idx
            .search("read_file", &ToolDefFilter::default(), DEFAULT_RECALL_K)
            .unwrap();
        assert!(!out.is_empty());
        assert_eq!(out[0].tool, "read_file");
        assert_eq!(out[0].server, "srv");
        assert_eq!(out[0].manifest_hash, "h1");
    }

    #[test]
    fn description_keywords_rank_relevant_above_irrelevant() {
        let idx = index(&[
            entry("a", "t1", "send an email message to a recipient", "h1"),
            entry("a", "t2", "list files in a directory", "h1"),
        ]);
        let out = idx
            .search("email message recipient", &ToolDefFilter::default(), 10)
            .unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].tool, "t1");
    }

    #[test]
    fn k_clamps() {
        let idx = index(&[
            entry("a", "t1", "alpha beta gamma", "h1"),
            entry("a", "t2", "alpha beta delta", "h1"),
        ]);
        let out = idx.search("alpha", &ToolDefFilter::default(), 0).unwrap();
        assert!(out.is_empty());
        let out = idx.search("alpha", &ToolDefFilter::default(), 99).unwrap();
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn floor_drops_below_floor_candidates() {
        let idx = index(&[
            entry("a", "t1", "alpha beta gamma delta", "h1"),
            entry("a", "t2", "alpha", "h1"),
        ]);
        // Query of 4 words: t1 hits all 4 (score 1.0), t2 hits 1 (0.25).
        let out = idx
            .search("alpha beta gamma delta", &ToolDefFilter { floor: 0.5 }, 10)
            .unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].tool, "t1");
    }

    #[test]
    fn remove_server_clears_only_that_server() {
        let idx = index(&[
            entry("a", "t1", "alpha beta", "h1"),
            entry("b", "t2", "alpha gamma", "h1"),
        ]);
        idx.remove_server("a").unwrap();
        let out = idx.search("alpha", &ToolDefFilter::default(), 10).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].server, "b");
    }

    #[test]
    fn candidates_expose_no_text() {
        // The no-text invariant, at type level: a candidate is ids +
        // score only. Constructing one from the entry's text field is a
        // compile error, so this test pins the shape by inspection.
        let c = ToolDefCandidate {
            server: "a".into(),
            tool: "t1".into(),
            manifest_hash: "h".into(),
            score: 1.0,
        };
        assert_eq!(
            (c.server.as_str(), c.tool.as_str(), c.manifest_hash.as_str()),
            ("a", "t1", "h")
        );
        // Field set is exactly {server, tool, manifest_hash, score}: no
        // description/schema field could exist at this size. The exact byte
        // size is layout-dependent (String = 24 bytes, struct alignment 8
        // pads the f32), so assert the size fits exactly those four fields
        // and no more: three Strings plus at most one aligned f32.
        let four_fields_max = 3 * std::mem::size_of::<String>()
            + std::mem::size_of::<f32>()
            + (std::mem::align_of::<String>() - std::mem::size_of::<f32>());
        let four_fields_min = 3 * std::mem::size_of::<String>() + std::mem::size_of::<f32>();
        let size = std::mem::size_of::<ToolDefCandidate>();
        assert!(
            size >= four_fields_min && size <= four_fields_max,
            "ToolDefCandidate size {size} does not match exactly the four fields \
             (min {four_fields_min}, max {four_fields_max}); a text field would exceed it"
        );
    }

    #[test]
    fn query_over_cap_is_truncated() {
        let long = "a".repeat(MAX_QUERY_CHARS + 50);
        let text = "a".repeat(MAX_QUERY_CHARS);
        let idx = index(&[entry("a", "tool_one", &text, "h1")]);
        // The cap applies in clean_query: the long query still works and
        // is clamped, not an error.
        let q = clean_query(&long).unwrap();
        assert_eq!(q.chars().count(), MAX_QUERY_CHARS);
        let out = idx.search(&long, &ToolDefFilter::default(), 10).unwrap();
        assert!(!out.is_empty());
        // An empty or flag-shaped query is an error, same as skills.
        assert!(clean_query("   ").is_err());
        assert!(clean_query("-x").is_err());
    }

    #[test]
    fn manifest_hash_change_replaces_the_entry() {
        let idx = index(&[entry("a", "t1", "alpha beta", "h1")]);
        idx.upsert(&entry("a", "t1", "alpha beta", "h2")).unwrap();
        let out = idx.search("alpha", &ToolDefFilter::default(), 10).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].manifest_hash, "h2");
    }
}
