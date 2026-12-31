//! The connected tools' trust state as data (#1042, `tole serve`): `tole plugin
//! list --json` for a client, with the owner's server list and the plugin lock
//! it would read at a terminal.
//!
//! Read-only and it starts nothing. The context it builds has `probe: false`,
//! so no configured server is ever launched to fetch its tools (a launch is
//! how a changed manifest is found at a terminal); a server the lock already
//! refuses (unapproved, revoked, another command or program file, a changed
//! bundle manifest or sandbox profile) says so from the lock and the files,
//! and one the lock admits reads `locked (not probed: ...)`, the owner's
//! cue to run `tole plugin list` at a terminal for the live check. Approving,
//! revoking and adding a server are owner-only commands, never a route.

use std::path::PathBuf;

use serde_json::{json, Value};
use tole_core::mcp::McpServerConfig;

use super::cmd::{run, Ctx, PluginAction};

const LEFT_OUT: &str = "approved (left out by the profile)";

/// The list's sentence, except for an approved server it calls not configured
/// because the profile of the process leaves it out.
fn sentence(name: &str, state: &str, left_out: &[String]) -> String {
    let off = state == "approved (not configured)" && left_out.iter().any(|n| n == name);
    if off { LEFT_OUT } else { state }.to_string()
}

/// The one word a client switches on, from the state sentence of the list:
/// `trusted` (approved, or locked and admitted), `changed`, `not_trusted`
/// (never approved, unreadable, or anything this function does not know),
/// `removed` (revoked, or approved but no longer configured) or `left_out`
/// (approved and configured, but the profile of this server leaves it out, so
/// no session here has it, #1599).
///
/// Only the two sentences that mean the lock admits the server are `trusted`.
/// A state this function does not recognise (a new refusal added to the list
/// later, or a row with no state at all) is `not_trusted`: the word must never
/// say a server is trusted because nobody taught this function its sentence.
fn trust(state: &str, revoked: bool) -> &'static str {
    if revoked || state.starts_with("revoked") || state.ends_with("(not configured)") {
        "removed"
    } else if state == LEFT_OUT {
        "left_out"
    } else if state.starts_with("changed") {
        "changed"
    } else if state == "approved" || state.starts_with("locked (not probed") {
        "trusted"
    } else {
        "not_trusted"
    }
}

/// The fields of a server row a client shows; the rest of `tole plugin list
/// --json` (paths, hashes of files, the sandbox details) stays at the terminal.
const FIELDS: [&str; 10] = [
    "name",
    "state",
    "tier",
    "source",
    "version",
    "approved_at",
    "secrets",
    "sandbox",
    "manifest_hash",
    "lock",
];

/// `servers` (each with a `trust` word), `notes` from the lock and `probed`
/// (always false). `specs` are the owner's servers
/// ([`crate::session::owner_mcp`]), `left_out` the names of those the profile
/// of the process leaves out, and `workspace` the folder whose project
/// lock applies.
pub fn state_json(
    specs: &[String],
    left_out: &[String],
    workspace: PathBuf,
) -> Result<Value, String> {
    let specs = specs
        .iter()
        .filter_map(|s| McpServerConfig::parse(s).ok())
        .collect();
    let never = |_: &McpServerConfig| Err("this view starts no server".to_string());
    let (mut ask, mut typed) = (|_: &str| false, |_: &str| String::new());
    let release = tole_core::secret_release::release();
    let mut ctx = Ctx {
        typed: &mut typed,
        probe_one: &|c, _| never(c),
        specs,
        user: tole_core::plugin_lock::Lockfile::user_path(),
        workspace,
        list: &never,
        interactive: false,
        ask: &mut ask,
        secrets: crate::provider_chain::process_secrets(&crate::config_apply::real_env),
        first_party: crate::plugin_gate::first_party_names(),
        sandbox: tole_core::sandbox::policy(),
        backend: tole_core::sandbox::detect(),
        mcp_grants: release
            .held_grants()
            .into_iter()
            .filter(|n| release.allows(n, "mcp"))
            .collect(),
        probe: false,
    };
    let out = run(PluginAction::List { json: true }, &mut ctx)?;
    let listed: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    let servers: Vec<Value> = listed["servers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            let text = |k: &str| row[k].as_str().unwrap_or("");
            let state = sentence(text("name"), text("state"), left_out);
            let mut v = json!({
                "trust": trust(&state, row["revoked"].as_bool().unwrap_or(false)),
            });
            for k in FIELDS {
                v[k] = row[k].clone();
            }
            v["state"] = state.into();
            v
        })
        .collect();
    Ok(json!({"servers": servers, "notes": listed["notes"], "probed": false}))
}

#[cfg(test)]
#[path = "../../tests/unit/plugin_view_tests.rs"]
mod tests;
