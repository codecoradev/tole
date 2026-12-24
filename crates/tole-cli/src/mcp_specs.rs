//! The MCP server specs of a session: the auto-detected presets merged
//! under the explicit `--mcp-server` flags.

use tole_cli::tool_roster::binary_available;

/// Auto-detected MCP presets: server specs attached with zero
/// configuration. Currently just the local `cora mcp` server when the
/// `cora` binary is on PATH — the full code-intel surface (callers,
/// impact, dead-code, review) without a manual flag.
#[cfg(feature = "mcp")]
pub(crate) fn auto_mcp_specs() -> Vec<String> {
    if binary_available("cora") {
        vec!["cora=cora mcp".to_string()]
    } else {
        Vec::new()
    }
}

/// The names of the connected servers a discussion's helper child starts with:
/// the `mcp_server` list of the config and, unless `no_auto_mcp` is set, the
/// auto presets (`auto` is injected like for [`merge_mcp_specs`]). A server
/// given only with the `--mcp-server` flag of this process is not one of them:
/// the helper is a separate `tole mission` that does not receive the flag.
#[cfg(feature = "mcp")]
pub(crate) fn helper_mcp_servers(
    cfg: Option<&tole_cli::config::Config>,
    auto: Vec<String>,
) -> Vec<String> {
    let explicit = cfg.and_then(|c| c.mcp_server.clone()).unwrap_or_default();
    let no_auto = cfg.and_then(|c| c.no_auto_mcp).unwrap_or(false);
    merge_mcp_specs(&explicit, no_auto, auto)
        .iter()
        .filter_map(|s| s.split('=').next())
        .map(str::to_string)
        .collect()
}

/// Merge explicit `--mcp-server` specs over the auto-detected presets.
/// An explicit spec with the same server name wins — the user said what
/// they meant. `auto` is injected so the merge is unit-testable without
/// depending on which binaries this machine happens to have.
#[cfg(feature = "mcp")]
pub(crate) fn merge_mcp_specs(
    explicit: &[String],
    no_auto_mcp: bool,
    auto: Vec<String>,
) -> Vec<String> {
    let mut specs = explicit.to_vec();
    if !no_auto_mcp {
        let explicit_names: Vec<&str> = explicit
            .iter()
            .map(|s| s.split('=').next().unwrap_or_default())
            .collect();
        for spec in auto {
            let name = spec.split('=').next().unwrap_or_default();
            if !explicit_names.contains(&name) {
                specs.push(spec);
            }
        }
    }
    specs
}

#[cfg(all(test, feature = "mcp"))]
#[path = "../tests/unit/mcp_specs_preset_tests.rs"]
mod mcp_preset_tests;
