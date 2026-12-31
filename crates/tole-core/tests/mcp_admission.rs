//! #680: a server the plugin lock refuses must contribute no model-visible
//! text at all: no tools (#599), and also no resources or prompts. The
//! decision is recorded on the session's own registry, so a host offers
//! `mcp_read` and `/mcp:` prompts only for servers that registry admitted,
//! and two sessions with different locks in one process never share it.

use tole_core::mcp::{register_server_tools, McpServerConfig};
use tole_core::plugin_lock::ManifestTool;
use tole_core::secrets::SecretSet;
use tole_core::tool::ToolRegistry;

fn server(name: &str) -> McpServerConfig {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mock_mcp.py");
    McpServerConfig::parse(&format!("{name}=python3 {script} full")).unwrap()
}

fn accept(_: &str, _: &str, _: &[ManifestTool]) -> Result<(), String> {
    Ok(())
}

fn refuse(_: &str, _: &str, _: &[ManifestTool]) -> Result<(), String> {
    Err("not approved in the plugin lock".to_string())
}

#[test]
fn a_refused_server_is_not_admitted_by_the_registry() {
    let cfg = server("unapproved");
    let mut reg = ToolRegistry::new();
    let names = register_server_tools(&mut reg, &cfg, &SecretSet::default(), &refuse);
    assert!(names.is_empty(), "the gate refused the tools");
    assert!(
        !reg.mcp_admitted("unapproved"),
        "so the host offers it no mcp_read entry and no prompts"
    );
}

/// Two sessions in one process (serve, the cron loop): one lock admits the
/// server, the other refuses it. Neither decision leaks into the other, and
/// a later refusal in the same session withdraws the admission.
#[test]
fn admission_is_per_registry_and_a_refusal_withdraws_it() {
    let cfg = server("shared");
    let (mut a, mut b) = (ToolRegistry::new(), ToolRegistry::new());
    register_server_tools(&mut a, &cfg, &SecretSet::default(), &accept);
    register_server_tools(&mut b, &cfg, &SecretSet::default(), &refuse);
    assert!(a.mcp_admitted("shared"), "session A's lock approved it");
    assert!(!b.mcp_admitted("shared"), "session B's lock refused it");
    // The admitted server really offers what the host would then expose.
    let extras = tole_core::mcp::probe_server_extras(&cfg);
    assert!(extras.resources && !extras.prompts.is_empty(), "{extras:?}");

    register_server_tools(&mut a, &cfg, &SecretSet::default(), &refuse);
    assert!(!a.mcp_admitted("shared"), "a later refusal withdraws it");
}

/// #1548: a server name holds no `_` and is short enough that the server part
/// of a registry name is never cut, so `mcp_cora_*` (the `internal` preset)
/// matches the server `cora` only, and a config built by hand with a bad name
/// registers nothing.
#[test]
fn a_server_name_cannot_make_another_servers_prefix() {
    use tole_core::approval::glob_match;
    use tole_core::discussion::mcp_registry_name;
    use tole_core::mcp::{valid_server_name, MAX_SERVER_NAME};
    for bad in [
        "cora_x",
        "cora_",
        "a b",
        "",
        &"a".repeat(MAX_SERVER_NAME + 1),
    ] {
        let parsed = McpServerConfig::parse(&format!("{bad}=true"));
        assert!(parsed.is_err() && !valid_server_name(bad), "{bad:?}");
    }
    let longest = "a".repeat(MAX_SERVER_NAME);
    assert!(mcp_registry_name(&longest, "t").ends_with(&format!("{longest}_t")));
    for other in ["cora-x", "coraX", "xcora", "cor", "cora2"] {
        assert!(valid_server_name(other));
        let name = mcp_registry_name(other, "search");
        assert!(!glob_match("mcp_cora_*", &name), "{name}");
    }
    assert!(glob_match("mcp_cora_*", &mcp_registry_name("cora", "x_y")));
    // a hand-built config with an invalid name registers no tool
    let mut cfg = server("valid");
    cfg.name = "cora_x".into();
    let mut reg = ToolRegistry::new();
    let names = register_server_tools(&mut reg, &cfg, &SecretSet::default(), &accept);
    assert!(names.is_empty() && reg.specs().is_empty(), "{names:?}");
}

/// MCP tools are `Write`: only a registry with an approver takes them.
fn with_asker() -> ToolRegistry {
    ToolRegistry::with_approver(tole_core::approval::AllowlistApprover::allow_only(vec![]))
}

fn many(name: &str, tools: Option<&[&str]>) -> McpServerConfig {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/many_mcp.py");
    let mut cfg = McpServerConfig::parse(&format!("{name}=python3 {script} 80")).unwrap();
    cfg.tools = tools.map(|t| t.iter().map(|s| s.to_string()).collect());
    cfg
}

/// #1552: only the listed tools register; a listed tool past the 64-tool cap
/// is reachable, a name the server does not offer is skipped, and the lock
/// still sees the whole manifest.
#[test]
fn a_tool_list_narrows_what_registers_but_not_what_is_admitted() {
    let seen = std::cell::Cell::new(0);
    let count = |_: &str, _: &str, t: &[ManifestTool]| {
        seen.set(t.len());
        Ok(())
    };
    let mut reg = with_asker();
    let cfg = many("few", Some(&["t3", "t79", "nope"]));
    let names = register_server_tools(&mut reg, &cfg, &SecretSet::default(), &count);
    assert_eq!(names, ["mcp_few_t3", "mcp_few_t79"]);
    assert_eq!(seen.get(), 80, "the lock decides on the whole manifest");
    assert_eq!(reg.specs().len(), 2);
    assert!(
        reg.get("mcp_few_t4").is_none(),
        "an unlisted tool is absent"
    );
    assert_eq!(
        reg.get("mcp_few_t3").unwrap().risk(),
        tole_core::tool::Risk::Write
    );

    let mut all = with_asker();
    let cfg = many("all", None);
    let names = register_server_tools(&mut all, &cfg, &SecretSet::default(), &accept);
    assert_eq!(
        names.len(),
        64,
        "no list: all tools up to the cap, as before"
    );
}

/// A listed name means the tool of that name, else the one that registers
/// under it; another tool or a longer name is not covered.
#[test]
fn a_listed_name_picks_one_tool() {
    let pick = |keep: &[&str], have: &[&str]| {
        let keep: Vec<String> = keep.iter().map(|s| s.to_string()).collect();
        let mut have = have.to_vec();
        let unknown = tole_core::mcp::retain_listed("cora", &keep, &mut have, |t| t);
        (have.join(" "), unknown.len())
    };
    let some = |s: &str| (s.to_string(), 0);
    assert_eq!(
        pick(&["cora.scan"], &["cora.scan_all", "cora.scan"]),
        some("cora.scan")
    );
    assert_eq!(pick(&["cora_scan"], &["cora.scan"]), some("cora.scan"));
    // Both register as `a_b`: the one the owner typed wins, in any order.
    assert_eq!(pick(&["a_b"], &["a.b", "a_b"]), some("a_b"));
    assert_eq!(pick(&["a.b"], &["a_b", "a.b"]), some("a.b"));
    assert_eq!(pick(&["*"], &["cora.scan"]), (String::new(), 1));
}

#[test]
fn a_changed_unlisted_tool_is_still_refused() {
    let mut reg = ToolRegistry::new();
    let cfg = many("changed", Some(&["t3"]));
    let names = register_server_tools(&mut reg, &cfg, &SecretSet::default(), &refuse);
    assert!(names.is_empty() && reg.specs().is_empty());
}
