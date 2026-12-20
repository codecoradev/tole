//! Tool-def-index wiring for a session (#875, phase 1 slice 2): today's
//! full roster, or the `ToolDefIndex` seam populated from the
//! first-party lock manifest, mirroring the skills seam wiring (#590,
//! `crates/tole-cli/src/skill/recall.rs`).
//!
//! Opt-in through the environment (the `TOLE_SKILL_INDEX` precedent —
//! env, not config, so a cloned repo cannot turn it on):
//!
//! - `TOLE_TOOL_DEF_INDEX`: unset/blank = off (the full roster loads
//!   exactly as before, zero behaviour change); `local` = the local
//!   lexical adapter over the first-party lock manifest.
//!   Any other value (including `uteke`, a later phase) is a startup
//!   error.
//!
//! The index is populated where MCP servers register
//! (`crate::tool_roster`): for each FIRST-PARTY server
//! (`[plugins] first_party` + the built-in names), every tool of its
//! locked snapshot is upserted as `(server, tool)` with the lock
//! entry's `manifest_hash`; an unapproved, revoked or moved server
//! removes its entries (`remove_server`). Third-party servers are not
//! indexed in phase 1 (design §5): their definitions stay
//! always-full-load.

use std::sync::Arc;
use tole_core::tools_def_index::{
    LocalToolDefIndex, SearchToolsTool, ToolDefEntry, ToolDefFilter, ToolDefIndex,
};

pub const INDEX_ENV: &str = "TOLE_TOOL_DEF_INDEX";

/// Which index decides what a task is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndexMode {
    /// Off (default): every registered tool's full definition loads, as
    /// before slice 2.
    #[default]
    Off,
    /// The local lexical adapter (`LocalToolDefIndex`), populated from
    /// the first-party lock manifest.
    Local,
}

/// The settings, from the environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ToolDefSettings {
    pub mode: IndexMode,
}

impl ToolDefSettings {
    /// Read the variable; a blank variable counts as unset.
    pub fn from_env(env: &dyn Fn(&str) -> Option<String>) -> Result<Self, String> {
        let get = |k: &str| {
            env(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let mut s = Self::default();
        if let Some(v) = get(INDEX_ENV) {
            s.mode = match v.as_str() {
                "local" => IndexMode::Local,
                "uteke" => {
                    return Err(format!(
                        "{INDEX_ENV}=uteke: the uteke adapter is phase 2; use local"
                    ))
                }
                _ => return Err(format!("{INDEX_ENV}={v:?}: expected local")),
            };
        }
        Ok(s)
    }

    /// From the real process environment.
    pub fn real() -> Result<Self, String> {
        Self::from_env(&crate::config_apply::real_env)
    }

    /// The index for `local` mode: a fresh in-process adapter.
    pub fn index(&self) -> Option<Arc<dyn ToolDefIndex>> {
        (self.mode == IndexMode::Local)
            .then(|| Arc::new(LocalToolDefIndex::new()) as Arc<dyn ToolDefIndex>)
    }
}

/// Upsert every tool of a locked snapshot into `index` (§4.2 step 3):
/// text = name + description + parameter names, hash = the lock entry's
/// `manifest_hash`. Never fails the session: an error is returned as a
/// warning string the caller prints.
pub fn index_server(
    index: &dyn ToolDefIndex,
    server: &str,
    tools: &[tole_core::plugin_lock::SnapshotTool],
    manifest_hash: &str,
) -> Result<(), String> {
    for t in tools {
        let entry = ToolDefEntry {
            server: server.into(),
            tool: t.name.clone(),
            text: tole_core::tools_def_index::snapshot_text(t),
            manifest_hash: manifest_hash.into(),
        };
        index.upsert(&entry)?;
    }
    Ok(())
}

/// A server lock change or revoke clears its entries. Best effort.
pub fn remove_server(index: &dyn ToolDefIndex, server: &str) -> Result<(), String> {
    index.remove_server(server)
}

/// Register the ReadOnly `search_tools` tool (`skill_search` pattern,
/// design §4.3). Only called in `local` mode.
pub fn register_search_tools(
    index: Arc<dyn ToolDefIndex>,
    registry: &mut tole_core::tool::ToolRegistry,
) -> Result<(), String> {
    registry
        .register(Box::new(SearchToolsTool::new(
            index,
            ToolDefFilter::default(),
        )))
        .map_err(|e| format!("registering search_tools: {e}"))
}

#[cfg(test)]
#[path = "../tests/unit/tool_def_recall_tests.rs"]
mod tests;
