//! `search_tools` and the registry side of deferred definitions (#1554).

use super::{clean_query, ToolDefFilter, ToolDefIndex, DEFAULT_RECALL_K, MAX_RECALL_K};
use crate::provider::tool_specs::{ToolSpecs, SEARCH_TOOLS, SELECTED_KEY, SELECT_ALL_KEY};
use crate::tool::{Risk, Tool, ToolRegistry};
use serde_json::{json, Value};
use std::sync::Arc;

/// Definition bytes in one result. A match past it is still selected, so its
/// definition is in the next request's tool list anyway.
const MAX_RESULT_BYTES: usize = 16 * 1024;
/// Longest `search_tools` description, in bytes: a provider may refuse a
/// request whose function description is over 1,024 characters.
const MAX_SUMMARY_BYTES: usize = 1024;

/// One deferred tool: the ids the index knows it by, and the spec the
/// registry sends for it once selected. The text comes from here (the
/// registered tool, so the admitted or locked manifest), never from the index.
#[derive(Debug, Clone)]
pub struct ToolDefinition {
    pub server: String,
    pub tool: String,
    /// The lock entry's hash its index entry was built from.
    pub manifest_hash: String,
    pub spec: Value,
}

impl ToolDefinition {
    /// The registry name, what a call uses.
    pub fn name(&self) -> &str {
        self.spec["function"]["name"].as_str().unwrap_or_default()
    }
}

/// The ReadOnly `search_tools` tool (design §4.3, the `skill_search`
/// pattern): finds deferred tools by meaning or exact name and returns their
/// definitions. The result is also the selection: the provider reads it from
/// the transcript and sends those tools from the next request on. Default
/// k=5, max 10. No match is an empty result with a note, never an error; an
/// index failure selects every deferred tool, so none becomes unreachable.
#[derive(Clone)]
pub struct SearchToolsTool {
    index: Arc<dyn ToolDefIndex>,
    filter: ToolDefFilter,
    defs: Vec<ToolDefinition>,
}

impl SearchToolsTool {
    pub fn new(
        index: Arc<dyn ToolDefIndex>,
        filter: ToolDefFilter,
        defs: Vec<ToolDefinition>,
    ) -> Self {
        Self {
            index,
            filter,
            defs,
        }
    }

    /// The matches for `query`: every exact registry name in it, then the
    /// index's, up to `k` in all.
    fn find(&self, query: &str, k: usize) -> Result<Vec<(&ToolDefinition, f32)>, String> {
        let mut hits: Vec<(&ToolDefinition, f32)> = query
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            .filter_map(|w| self.defs.iter().find(|d| d.name() == w))
            .map(|d| (d, 1.0))
            .collect();
        let named: std::collections::HashSet<&str> = hits.iter().map(|(d, _)| d.name()).collect();
        let k_all = k.max(named.len());
        for c in self.index.search(query, &self.filter, k)? {
            // An id with no deferred tool of the same manifest is dropped.
            let def = self.defs.iter().find(|d| {
                d.server == c.server && d.tool == c.tool && d.manifest_hash == c.manifest_hash
            });
            hits.extend(def.map(|d| (d, c.score)));
        }
        let mut seen = std::collections::HashSet::new();
        hits.retain(|(d, _)| seen.insert(d.name()));
        hits.truncate(k_all);
        Ok(hits)
    }
}

impl Tool for SearchToolsTool {
    fn name(&self) -> &str {
        SEARCH_TOOLS
    }

    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }

    fn summary(&self) -> String {
        let mut out = String::from(
            "Load connected (MCP) tools, whose definitions are not in your tool list yet. Search \
             by need or exact name; matches join the list from the next step. Available: ",
        );
        for (i, d) in self.defs.iter().enumerate() {
            let left = self.defs.len() - i;
            // Room for the note, unless this is the last name.
            let room = if left == 1 {
                0
            } else {
                ", and 9999 more".len()
            };
            if out.len() + 2 + d.name().len() + room > MAX_SUMMARY_BYTES {
                out.push_str(&format!(", and {left} more"));
                break;
            }
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(d.name());
        }
        out
    }

    fn describe(&self, input: &Value) -> String {
        let q = input.get("query").and_then(Value::as_str).unwrap_or("?");
        format!("search tools ({}): {q:?}", self.index.label())
    }

    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "What the tool should help with, or exact tool names" },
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
        // A bad query is the model's error; a failure of the index is not.
        let query = clean_query(query)?;
        let limit = input
            .get("limit")
            .and_then(Value::as_u64)
            .map_or(DEFAULT_RECALL_K, |n| n as usize)
            .clamp(1, MAX_RECALL_K);
        let hits = match self.find(&query, limit) {
            Ok(h) => h,
            Err(e) => {
                return Ok(json!({
                    "index": self.index.label(),
                    SELECTED_KEY: [],
                    SELECT_ALL_KEY: true,
                    "note": format!("tool index unavailable: {e}; every connected tool is now in your tool list"),
                }))
            }
        };
        let mut left = MAX_RESULT_BYTES;
        let tools: Vec<Value> = hits
            .iter()
            .map(|(d, score)| {
                let mut hit = json!({
                    "server": d.server,
                    "tool": d.tool,
                    "name": d.name(),
                    "score": score,
                });
                let f = &d.spec["function"];
                let size = f.to_string().len();
                if size <= left {
                    left -= size;
                    hit["description"] = f["description"].clone();
                    hit["parameters"] = f["parameters"].clone();
                }
                hit
            })
            .collect();
        let note = tools.is_empty().then_some(
            "no tool matched above the floor; try other words or an exact name from this tool's description",
        );
        Ok(json!({
            "index": self.index.label(),
            SELECTED_KEY: tools,
            "note": note,
        }))
    }
}

/// The definition of a selected tool: its registry `spec` with the
/// `parameters` its server declared, when they could be used.
pub fn selected_spec(mut spec: Value, parameters: Option<Value>) -> Value {
    if let Some(p) = parameters {
        spec["function"]["parameters"] = p;
    }
    spec
}

impl ToolRegistry {
    /// Leaves the definition of `name` out of [`Self::wire_specs`] until it is
    /// selected. The tool stays registered: lookup, approval and risk are
    /// those of any other tool. Only a connected tool can be deferred.
    pub fn defer(&mut self, name: &str) {
        if self.get(name).is_some_and(|t| t.declared().is_some()) {
            self.deferred.insert(name.to_string());
        }
    }

    /// The definitions a provider sends: [`Self::specs`], with the deferred
    /// tools apart and carrying the schema their server declared. With
    /// nothing deferred the request is the same, byte for byte.
    pub fn wire_specs(&self) -> ToolSpecs {
        let (deferred, base): (Vec<Value>, Vec<Value>) = self.specs().into_iter().partition(|s| {
            s["function"]["name"]
                .as_str()
                .is_some_and(|n| self.deferred.contains(n))
        });
        let deferred = deferred.into_iter().map(|spec| {
            let tool = spec["function"]["name"].as_str().and_then(|n| self.get(n));
            let parameters = tool.and_then(|t| t.declared()).and_then(|d| d.parameters);
            selected_spec(spec, parameters)
        });
        ToolSpecs::new(base, deferred.collect())
    }
}
