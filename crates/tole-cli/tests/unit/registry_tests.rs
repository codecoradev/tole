//! Tests of the registry builders.

use super::*;

#[cfg(test)]
mod chat_todo_tests {
    use super::*;

    /// Issue #276 regression: the chat face registers both todo tools
    /// (and only todo_read in plan mode).
    #[test]
    fn chat_registers_todo_tools_and_respects_plan_mode() {
        let mut reg =
            ToolRegistry::with_approver(tole_core::approval::AllowlistApprover::allow_only(vec![]));
        tool_roster::register_todo(&mut reg, &[], false).unwrap();
        assert!(reg.get("todo_read").is_some());
        assert!(reg.get("todo_write").is_some());
        let mut plan = ToolRegistry::new();
        tool_roster::register_todo(&mut plan, &[], true).unwrap();
        assert!(plan.get("todo_read").is_some());
        assert!(plan.get("todo_write").is_none());
    }

    /// Issue #294 regression: the server-level registry of the MCP HTTP
    /// face must be read-only under plan mode (absent, not just denied).
    #[cfg(all(feature = "mcp-http", feature = "shell-tools"))]
    #[test]
    fn mcp_server_registry_is_read_only_under_plan_mode() {
        use tole_core::tool::Risk;
        let normal = build_server_registry_for_mcp(None, false).unwrap();
        assert!(
            normal.specs().iter().any(|s| normal
                .get(s["function"]["name"].as_str().unwrap())
                .unwrap()
                .risk()
                != Risk::ReadOnly),
            "non-plan registry must expose write tools"
        );
        let plan = build_server_registry_for_mcp(None, true).unwrap();
        let specs = plan.specs();
        assert!(!specs.is_empty());
        for spec in &specs {
            let name = spec["function"]["name"].as_str().unwrap();
            assert_eq!(
                plan.get(name).unwrap().risk(),
                Risk::ReadOnly,
                "{name} must not survive plan mode"
            );
        }
    }

    /// cora 0.19 scan MAJOR: the MCP HTTP face's server-level file tools
    /// must be rooted at `--workspace`, not the process cwd.
    #[cfg(all(feature = "mcp-http", feature = "shell-tools"))]
    #[test]
    fn mcp_server_registry_file_tools_are_rooted_at_workspace() {
        let ws = crate::test_dir::TestDir::new("tole-mcp-ws");
        std::fs::write(ws.join("only-in-ws.txt"), "rooted").unwrap();
        let ws_arg = ws.to_str().unwrap().to_string();
        let reg = build_server_registry_for_mcp(Some(&ws_arg), false).unwrap();
        let out = reg
            .get("read_file")
            .unwrap()
            .execute(serde_json::json!({ "path": "only-in-ws.txt" }))
            .unwrap();
        assert_eq!(out["content"], serde_json::json!("rooted"));
        let _ = std::fs::remove_dir_all(&ws);
    }
}
