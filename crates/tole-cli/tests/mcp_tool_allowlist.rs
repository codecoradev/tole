//! #1552: the roster every face builds from applies the owner's
//! `[mcp_tools]` list. One test in its own process: the lists and the data
//! dir are process-wide.

#![cfg(feature = "mcp")]

mod common;
use common::TestDir;
use tole_cli::tool_roster::{build, Roster};
use tole_core::approval::{Approver, ToolRequest, Verdict};
use tole_core::mcp::McpServerConfig;
use tole_core::plugin_lock::{manifest_hash, LockEntry, Lockfile, LOCK_FILE};

struct Deny;
impl Approver for Deny {
    fn decide(&self, _req: &ToolRequest<'_>) -> Verdict {
        Verdict::Deny
    }
}

#[test]
fn the_roster_registers_only_the_listed_tools() {
    let dir = TestDir::new("tole-roster-1552");
    std::fs::create_dir_all(dir.join("tole")).unwrap();
    std::fs::create_dir_all(dir.join("ws")).unwrap();
    // SAFETY (edition 2021: safe call): the only test in this binary.
    std::env::set_var("CODECORA_HOME", &dir);
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tole-core/tests/fixtures/many_mcp.py"
    );
    let spec = |n: &str| McpServerConfig::parse(&format!("{n}=python3 {script} 5")).unwrap();
    let (listed, free, none) = (spec("listed"), spec("free"), spec("none"));
    let mut lock = Lockfile::default();
    for cfg in [&listed, &free, &none] {
        let (version, tools) = tole_core::mcp::list_manifest(cfg).unwrap();
        let source = tole_cli::plugin_gate::source_of(cfg);
        let entry = LockEntry {
            integrity: tole_cli::plugin_gate::integrity(&source),
            source,
            version,
            manifest_hash: manifest_hash(&tools),
            ..Default::default()
        };
        lock.servers.insert(cfg.name.clone(), entry);
    }
    lock.save(&dir.join("tole").join(LOCK_FILE)).unwrap();

    let lists = tole_cli::mcp_tools::Exposed::from([
        ("listed".into(), vec!["t2".into()]),
        ("none".into(), vec!["gone".into()]),
    ]);
    tole_cli::mcp_tools::set(lists.clone()).unwrap();
    assert!(tole_cli::mcp_tools::set(lists).is_ok(), "same value again");
    assert!(tole_cli::mcp_tools::set(Default::default()).is_err());

    let mut roster = Roster::new(dir.join("ws"));
    roster.mcp_servers = vec![listed, free, none];
    let notices = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    roster.mcp_notices = Some(notices.clone());
    let reg = build(Deny, roster).unwrap();
    let count = |p: &str| {
        let specs = reg.specs();
        let names = specs.iter().filter_map(|s| s["function"]["name"].as_str());
        names.filter(|n| n.starts_with(p)).count()
    };
    assert_eq!(count("mcp_listed_"), 1);
    assert!(reg.get("mcp_listed_t2").is_some());
    assert_eq!(count("mcp_free_"), 5, "a server without a list keeps all");
    // The owner is told why a server whose list matches nothing is empty.
    let notices = notices.lock().unwrap();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].server, "none");
    assert!(notices[0].reason.contains("[mcp_tools]"));

    // A discussion helper cannot be promised a hidden tool.
    let servers = ["listed".to_string(), "free".to_string()];
    let ask = |s: &str| tole_cli::discuss::helper_tools::resolve(&[s.to_string()], &servers);
    assert!(ask("listed.t2").is_ok() && ask("free.t1").is_ok());
    assert!(ask("listed.t1").unwrap_err().contains("[mcp_tools]"));
    // A resumed one whose list was narrowed since is refused too.
    let reach = |t: &str| {
        tole_cli::discuss::helper_tools::tools_reach(&[], &[t.to_string()], &Default::default())
    };
    assert!(reach("mcp_listed_t2").is_ok() && reach("mcp_free_t1").is_ok());
    assert!(reach("mcp_listed_t1").unwrap_err().contains("[mcp_tools]"));
}
