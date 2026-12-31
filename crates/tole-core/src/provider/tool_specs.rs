//! The `tools` array of a request when some definitions are deferred
//! (#1554): the stable base, then the deferred tools the transcript selected.
//!
//! The selection is a pure function of the transcript the request is built
//! from, so it holds from the next request of the same turn, for every
//! provider of a failover chain, and after a resume, with nothing to store.
//! The transcript is append-only, so the array only grows at its end; a
//! compaction starts a new prefix anyway and drops what it summarized (the
//! model can select again).

use crate::entry::Entry;
use serde_json::Value;
use std::collections::HashSet;

/// The tool whose results select deferred tools.
pub const SEARCH_TOOLS: &str = "search_tools";
/// Key of its result: the matches, each with the tool's registry `name`.
pub const SELECTED_KEY: &str = "tools";
/// Key of its result: `true` selects every deferred tool (index failure).
pub const SELECT_ALL_KEY: &str = "all";

/// Tool definitions for a provider, from
/// [`ToolRegistry::wire_specs`](crate::tool::ToolRegistry::wire_specs). A
/// plain `Vec` of specs converts into one with nothing deferred.
#[derive(Debug, Clone, Default)]
pub struct ToolSpecs {
    base: Vec<Value>,
    deferred: Vec<Value>,
    /// Deferred tools in the last request ([`Self::changed`]).
    sent: usize,
}

impl From<Vec<Value>> for ToolSpecs {
    fn from(base: Vec<Value>) -> Self {
        Self::new(base, Vec::new())
    }
}

fn name(spec: &Value) -> &str {
    spec["function"]["name"].as_str().unwrap_or_default()
}

impl ToolSpecs {
    pub fn new(base: Vec<Value>, deferred: Vec<Value>) -> Self {
        Self {
            base,
            deferred,
            sent: 0,
        }
    }

    /// How many definitions it holds, sent or not.
    pub(crate) fn count(&self) -> usize {
        self.base.len() + self.deferred.len()
    }

    /// The definitions left out until selected.
    pub fn deferred(&self) -> &[Value] {
        &self.deferred
    }

    /// The `tools` array for a request over `transcript`.
    pub fn for_transcript(&self, transcript: &[Entry]) -> Vec<&Value> {
        let mut out: Vec<&Value> = self.base.iter().collect();
        out.extend(self.selected(transcript));
        out
    }

    /// The deferred tools `transcript` selected, in selection order: named
    /// in a `search_tools` result, or called by name without one.
    fn selected(&self, transcript: &[Entry]) -> Vec<&Value> {
        let mut out: Vec<&Value> = Vec::new();
        if self.deferred.is_empty() {
            return out;
        }
        let mut add = |wanted: &str| {
            if !out.iter().any(|s| name(s) == wanted) {
                out.extend(self.deferred.iter().find(|s| name(s) == wanted));
            }
        };
        let mut searches: HashSet<&str> = HashSet::new();
        for e in transcript {
            match e.kind.as_str() {
                "intent" => match e.payload["tool"].as_str() {
                    Some(SEARCH_TOOLS) => {
                        searches.insert(&e.id);
                    }
                    Some(tool) => add(tool),
                    None => {}
                },
                "tool_result" => {
                    let parent = e.parent_id.as_deref().unwrap_or_default();
                    if !searches.contains(parent) {
                        continue;
                    }
                    let output = &e.payload["output"];
                    if output[SELECT_ALL_KEY] == true {
                        self.deferred.iter().for_each(|s| add(name(s)));
                    }
                    for hit in output[SELECTED_KEY].as_array().into_iter().flatten() {
                        add(hit["name"].as_str().unwrap_or_default());
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Whether the request over `transcript` sends other tools than the last
    /// one did. The prompt cache then misses by design (tools come first in
    /// the prefix), which must not count as a lost cache write (#1474).
    pub(crate) fn changed(&mut self, transcript: &[Entry]) -> bool {
        let now = self.selected(transcript).len();
        std::mem::replace(&mut self.sent, now) != now
    }
}

#[cfg(test)]
#[path = "../../tests/unit/tool_specs_tests.rs"]
mod tests;
