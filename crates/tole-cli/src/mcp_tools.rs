//! `[mcp_tools]` (#1552): which tools of a connected MCP server are offered
//! to the model, and what their definitions cost. User config only: a
//! repository must not be able to hide tools such as the review ones. The
//! list only narrows; the plugin lock still checks the whole manifest.

use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Server name to the server-side tool names it may register.
pub type Exposed = BTreeMap<String, Vec<String>>;

/// Definitions of one server from this size on are reported at start-up.
const REPORT_FROM_TOKENS: usize = 2_000;

static EXPOSED: OnceLock<Exposed> = OnceLock::new();

/// Set the process-wide lists, once at start-up; a different second value is
/// refused, as `tole_core::sandbox::set_policy` does.
pub fn set(lists: Exposed) -> Result<(), String> {
    if *EXPOSED.get_or_init(|| lists.clone()) != lists {
        return Err("the MCP tool lists are already set".into());
    }
    Ok(())
}

/// [`set`] from the layered config; a refusal is a warning.
pub fn set_from(cfg: Option<&crate::config::Config>) {
    let lists = cfg.and_then(|c| c.mcp_tools.clone()).unwrap_or_default();
    if let Err(e) = set(lists) {
        eprintln!("tole: warning: {e}");
    }
}

/// The tools `server` may register; `None`: no list, so all of them.
pub fn exposed(server: &str) -> Option<Vec<String>> {
    EXPOSED.get()?.get(server).cloned()
}

/// Whether the owner's lists let `server` offer `tool`.
pub fn offers(server: &str, tool: &str) -> bool {
    let name = |t: &str| tole_core::discussion::mcp_registry_name(server, t);
    exposed(server).is_none_or(|l| l.iter().any(|k| name(k) == name(tool)))
}

/// Config check: a list names at least one tool, and no name is blank.
pub fn check(lists: &Exposed) -> Result<(), String> {
    for (server, tools) in lists {
        if tools.is_empty() || tools.iter().any(|t| t.trim().is_empty()) {
            return Err(format!(
                "mcp_tools.{server} must list tool names (to use none, remove the server)"
            ));
        }
    }
    Ok(())
}

/// The server name of a `name=command` spec.
fn server_of(spec: &str) -> &str {
    spec.split('=').next().unwrap_or_default()
}

/// The server names of `specs`.
pub fn names(specs: &[String]) -> Vec<String> {
    specs.iter().map(|s| server_of(s).to_string()).collect()
}

/// The specs a session of a profile attaches: those its `mcp_servers` names
/// (`None`: all). A name adds nothing, it only keeps a configured server.
pub fn kept(specs: &[String], keep: Option<&[String]>) -> Vec<String> {
    let on = |s: &&String| keep.is_none_or(|k| k.iter().any(|n| n == server_of(s)));
    specs.iter().filter(on).cloned().collect()
}

/// [`kept`] for the profile of this process, saying on stderr what it leaves
/// out and which name is no configured server.
pub fn for_profile(specs: Vec<String>, p: Option<&crate::profile::Profile>) -> Vec<String> {
    let Some((p, keep)) = p.and_then(|p| Some((p, p.mcp_servers.as_deref()?))) else {
        return specs;
    };
    for n in keep
        .iter()
        .filter(|n| !specs.iter().any(|s| server_of(s) == **n))
    {
        eprintln!(
            "tole: profile `{}`: no MCP server `{n}` is configured",
            p.name
        );
    }
    let on = kept(&specs, Some(keep));
    let off: Vec<&str> = specs
        .iter()
        .filter(|s| !on.contains(s))
        .map(|s| server_of(s))
        .collect();
    if !off.is_empty() {
        eprintln!(
            "tole: profile `{}` leaves out MCP server(s): {}",
            p.name,
            off.join(", ")
        );
    }
    on
}

/// The warning printed when a project config carries `[mcp_tools]`.
pub fn ignored_warning(shown: &str) -> String {
    format!(
        "ignoring `mcp_tools` in project config {shown}: the tools of an MCP server can only \
         be limited in the user config"
    )
}

/// Approximate tokens of one definition as sent (4 bytes per token).
fn tokens(spec: &Value) -> usize {
    spec.to_string().len().div_ceil(4)
}

/// What the definitions of `server`'s registered tools `names` add to every
/// request: a total from [`REPORT_FROM_TOKENS`] on, and with `verbose` always,
/// followed by each tool, largest first.
pub fn cost_lines(server: &str, names: &[String], specs: &[Value], verbose: bool) -> Vec<String> {
    let mut each: Vec<(usize, &str)> = specs
        .iter()
        .filter_map(|s| Some((tokens(s), s["function"]["name"].as_str()?)))
        .filter(|(_, n)| names.iter().any(|x| x == n))
        .collect();
    let total: usize = each.iter().map(|(t, _)| t).sum();
    if each.is_empty() || (total < REPORT_FROM_TOKENS && !verbose) {
        return Vec::new();
    }
    each.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let mut out = vec![format!(
        "mcp[{server}]: {} tool definitions add about {total} tokens to every request; \
         `[mcp_tools]` in the user config limits them",
        each.len()
    )];
    if verbose {
        out.extend(
            each.iter()
                .map(|(t, n)| format!("mcp[{server}]:   {t:>5}  {n}")),
        );
    }
    out
}

#[cfg(test)]
#[path = "../tests/unit/mcp_tools_tests.rs"]
mod tests;
