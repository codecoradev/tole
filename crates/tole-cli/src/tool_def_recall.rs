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
//! With the index on, [`defer_tools`] runs once the roster is complete: the
//! tools of FIRST-PARTY servers (`[plugins] first_party` + the built-in
//! names) are indexed from their lock entry, left out of the requests and
//! named by `search_tools`, whose results select them (#1554). It starts from
//! what registered, so a refused, revoked or filtered tool is never offered.
//! Third-party servers are not indexed (design §5): their definitions stay
//! always-full-load.

use std::sync::Arc;
use tole_core::tools_def_index::{
    LocalToolDefIndex, SearchToolsTool, ToolDefEntry, ToolDefFilter, ToolDefIndex, ToolDefinition,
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
/// design §4.3) over the deferred tools `defs`.
pub fn register_search_tools(
    index: Arc<dyn ToolDefIndex>,
    defs: Vec<ToolDefinition>,
    registry: &mut tole_core::tool::ToolRegistry,
) -> Result<(), String> {
    registry
        .register(Box::new(SearchToolsTool::new(
            index,
            ToolDefFilter::default(),
            defs,
        )))
        .map_err(|e| format!("registering search_tools: {e}"))
}

/// The end of the roster build (#1554): with the index on, defer the
/// first-party MCP tools of `reg`. A bad setting is a startup error; an index
/// failure is a warning and every definition is sent, as with the index off.
#[cfg(feature = "mcp")]
pub fn defer_tools(
    reg: &mut tole_core::tool::ToolRegistry,
    lock: &std::collections::BTreeMap<String, tole_core::plugin_lock::LockEntry>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(), String> {
    let Some(index) = ToolDefSettings::from_env(env)?.index() else {
        return Ok(());
    };
    if let Err(e) = defer_into(index, reg, lock, &always_sent(env)) {
        eprintln!("tole: tool index: {e}; every tool definition is sent");
    }
    Ok(())
}

/// Tools a prompt or the owner names, so the model must find them in its
/// list: the review pair (the system prompt and the review gate name both)
/// and the connected tools a discussion's owner allowed its helpers.
#[cfg(feature = "mcp")]
fn always_sent(env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let mut names = crate::session::assemble::CORA_REVIEW_TOOLS
        .map(str::to_string)
        .to_vec();
    names.extend(
        tole_core::child_env::discussion_scope(env)
            .map(|s| s.tools)
            .unwrap_or_default(),
    );
    names
}

/// All or nothing: on an error no tool of `reg` is deferred.
#[cfg(feature = "mcp")]
fn defer_into(
    index: Arc<dyn ToolDefIndex>,
    reg: &mut tole_core::tool::ToolRegistry,
    lock: &std::collections::BTreeMap<String, tole_core::plugin_lock::LockEntry>,
    always_sent: &[String],
) -> Result<(), String> {
    let first_party = crate::plugin_gate::first_party_names();
    let mut defs = Vec::new();
    for spec in reg.specs() {
        let name = spec["function"]["name"].as_str().unwrap_or_default();
        let Some(d) = reg.get(name).and_then(|t| t.declared()) else {
            continue;
        };
        if !first_party.contains(&d.server) || always_sent.iter().any(|n| n == name) {
            continue;
        }
        // Nothing locked, or a version-1 entry (only its hash is known).
        let Some((entry, tool)) = lock
            .get(&d.server)
            .and_then(|e| Some((e, e.manifest.iter().find(|t| t.name == d.tool)?)))
        else {
            continue;
        };
        let hash = &entry.manifest_hash;
        index_server(index.as_ref(), &d.server, std::slice::from_ref(tool), hash)?;
        defs.push(ToolDefinition {
            server: d.server,
            tool: d.tool,
            manifest_hash: hash.clone(),
            spec: tole_core::tools_def_index::selected_spec(spec, d.parameters),
        });
    }
    if defs.is_empty() {
        return Ok(());
    }
    let names: Vec<String> = defs.iter().map(|d| d.name().to_string()).collect();
    register_search_tools(index, defs, reg)?;
    names.iter().for_each(|n| reg.defer(n));
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/tool_def_recall_tests.rs"]
mod tests;
