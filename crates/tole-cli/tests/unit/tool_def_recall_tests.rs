use super::*;

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |k| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
}

#[test]
fn settings_default_off_and_reject_bad_values() {
    assert_eq!(
        ToolDefSettings::from_env(&env(&[])).unwrap(),
        ToolDefSettings::default()
    );
    // Blank counts as unset.
    assert_eq!(
        ToolDefSettings::from_env(&env(&[(INDEX_ENV, "  ")])).unwrap(),
        ToolDefSettings::default()
    );
    assert_eq!(
        ToolDefSettings::from_env(&env(&[(INDEX_ENV, " local ")]))
            .unwrap()
            .mode,
        IndexMode::Local
    );
    assert!(ToolDefSettings::from_env(&env(&[(INDEX_ENV, "bogus")])).is_err());
    assert!(ToolDefSettings::from_env(&env(&[(INDEX_ENV, "uteke")])).is_err());
}

#[test]
fn off_mode_has_no_index() {
    let s = ToolDefSettings::default();
    assert!(s.index().is_none());
}

#[test]
fn local_mode_registers_search_tools_off_mode_does_not() {
    use tole_core::tool::ToolRegistry;
    let mut reg = ToolRegistry::new();
    // Off: nothing is registered (zero behaviour change).
    assert!(ToolDefSettings::default().index().is_none());
    assert!(reg.get("search_tools").is_none());
    // Local: the ReadOnly tool registers.
    let idx = ToolDefSettings {
        mode: IndexMode::Local,
    }
    .index()
    .unwrap();
    register_search_tools(idx.clone(), Vec::new(), &mut reg).unwrap();
    let tool = reg.get("search_tools").unwrap();
    assert_eq!(tool.risk(), tole_core::tool::Risk::ReadOnly);
}

fn snap(name: &str, description: &str, schema: &str) -> tole_core::plugin_lock::SnapshotTool {
    tole_core::plugin_lock::SnapshotTool {
        name: name.into(),
        description: description.into(),
        schema: schema.into(),
        description_hash: tole_core::plugin_lock::sha(description.as_bytes()),
        schema_hash: tole_core::plugin_lock::sha(schema.as_bytes()),
    }
}

/// The deferred definitions of `tools`, with a text of their own.
fn defs(tools: &[tole_core::plugin_lock::SnapshotTool]) -> Vec<ToolDefinition> {
    tools
        .iter()
        .map(|t| ToolDefinition {
            server: "srv".into(),
            tool: t.name.clone(),
            manifest_hash: "sha256:h1".into(),
            spec: serde_json::json!({"type": "function", "function": {
                "name": format!("mcp_srv_{}", t.name),
                "description": "from the registry",
                "parameters": {"type": "object"},
            }}),
        })
        .collect()
}

#[test]
fn flag_on_populates_from_the_lock_and_search_returns_the_candidate() {
    let idx = ToolDefSettings {
        mode: IndexMode::Local,
    }
    .index()
    .unwrap();
    let tools = vec![
        snap(
            "send_email",
            "send an email to a recipient",
            r#"{"properties": {"to": {"type": "string"}, "body": {"type": "string"}}}"#,
        ),
        snap(
            "list_files",
            "list files in a directory",
            r#"{"properties": {"path": {"type": "string"}}}"#,
        ),
    ];
    index_server(idx.as_ref(), "cora", &tools, "sha256:h1").unwrap();
    let out = idx
        .search("email recipient", &ToolDefFilter::default(), 5)
        .unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].tool, "send_email");
    assert_eq!(out[0].server, "cora");
    assert_eq!(out[0].manifest_hash, "sha256:h1");
}

#[test]
fn snapshot_text_is_name_description_and_parameter_names() {
    let t = snap(
        "send_email",
        "send an email",
        r#"{"properties": {"to": {}, "body": {}}}"#,
    );
    let text = tole_core::tools_def_index::snapshot_text(&t);
    assert!(text.contains("send_email"));
    assert!(text.contains("send an email"));
    // serde_json maps are sorted (BTreeMap), so parameter-name order is
    // alphabetical — assert the names as tokens, not as an ordered phrase.
    let tokens: Vec<&str> = text.split_whitespace().collect();
    assert!(tokens.contains(&"to"), "tokens: {tokens:?}");
    assert!(tokens.contains(&"body"), "tokens: {tokens:?}");
}

#[test]
fn search_tools_returns_the_registered_definition_never_index_text() {
    use serde_json::json;

    let idx = ToolDefSettings {
        mode: IndexMode::Local,
    }
    .index()
    .unwrap();
    let tools = vec![snap(
        "SECRETWORD_tool",
        "contains SECRETDESC marker",
        r#"{"properties": {"SECRETPARAM": {}}}"#,
    )];
    index_server(idx.as_ref(), "srv", &tools, "sha256:h1").unwrap();
    let mut reg = tole_core::tool::ToolRegistry::new();
    register_search_tools(idx.clone(), defs(&tools), &mut reg).unwrap();
    let out = reg
        .get("search_tools")
        .unwrap()
        .execute(json!({"query": "SECRETWORD SECRETDESC SECRETPARAM"}))
        .unwrap();
    let s = out.to_string();
    assert!(
        !s.contains("SECRETDESC"),
        "output must not carry the index's description text"
    );
    assert!(
        !s.contains("SECRETPARAM"),
        "output must not carry the index's schema text"
    );
    assert!(s.contains("SECRETWORD_tool"), "the tool id is the hit");
    assert!(out["tools"][0]["score"].is_number());
    assert_eq!(out["tools"][0]["name"], "mcp_srv_SECRETWORD_tool");
    assert_eq!(out["tools"][0]["description"], "from the registry");
    assert_eq!(out["tools"][0]["parameters"], json!({"type": "object"}));
}

/// An index entry of another manifest, or of a tool that is not deferred,
/// is dropped.
#[test]
fn an_id_that_matches_no_deferred_tool_is_dropped() {
    let idx = LocalToolDefIndex::new();
    let tools = vec![snap("known", "alpha beta", "{}")];
    index_server(&idx, "srv", &tools, "sha256:other").unwrap();
    index_server(&idx, "gone", &tools, "sha256:h1").unwrap();
    let mut reg = tole_core::tool::ToolRegistry::new();
    register_search_tools(Arc::new(idx), defs(&tools), &mut reg).unwrap();
    let tool = reg.get("search_tools").unwrap();
    let search = |q: &str| tool.execute(serde_json::json!({ "query": q })).unwrap();
    assert_eq!(search("alpha beta")["tools"], serde_json::json!([]));
    // The exact name needs no index entry.
    let hit = search("please load mcp_srv_known, now");
    assert_eq!(hit["tools"][0]["tool"], "known");
}

/// An index that fails, at filling or at searching.
#[cfg(feature = "mcp")]
struct Broken {
    fill: bool,
}
#[cfg(feature = "mcp")]
impl ToolDefIndex for Broken {
    fn label(&self) -> &'static str {
        "broken"
    }
    fn search(
        &self,
        _: &str,
        _: &ToolDefFilter,
        _: usize,
    ) -> Result<Vec<tole_core::tools_def_index::ToolDefCandidate>, String> {
        Err("poisoned".into())
    }
    fn upsert(&self, e: &ToolDefEntry) -> Result<(), String> {
        // The second tool fails: the first must not stay deferred.
        if self.fill && e.tool == "t2" {
            return Err("poisoned".into());
        }
        Ok(())
    }
    fn remove_server(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(feature = "mcp")]
#[test]
fn an_index_failure_leaves_every_definition_in_the_request() {
    use tole_core::approval::AllowlistApprover;
    use tole_core::plugin_lock::LockEntry;
    let tools = vec![snap("t1", "one", "{}"), snap("t2", "two", "{}")];
    let entry = LockEntry {
        manifest_hash: "sha256:h1".into(),
        manifest: tools,
        ..Default::default()
    };
    let lock = std::collections::BTreeMap::from([("cora".to_string(), entry)]);
    let registry = || {
        let mut reg =
            tole_core::tool::ToolRegistry::with_approver(AllowlistApprover::allow_only(Vec::new()));
        for t in ["t1", "t2"] {
            reg.register(Box::new(tole_core::mcp::McpTool::new(
                "cora".into(),
                format!("mcp_cora_{t}"),
                t.into(),
                t.into(),
            )))
            .unwrap();
        }
        reg
    };
    // Filling fails: as with the flag off.
    let mut reg = registry();
    assert!(defer_into(Arc::new(Broken { fill: true }), &mut reg, &lock, &[]).is_err());
    assert!(reg.get("search_tools").is_none());
    assert!(reg.wire_specs().deferred().is_empty());
    // Searching fails: the result selects every deferred tool.
    let mut reg = registry();
    defer_into(Arc::new(Broken { fill: false }), &mut reg, &lock, &[]).unwrap();
    assert_eq!(reg.wire_specs().deferred().len(), 2);
    let out = reg
        .get("search_tools")
        .unwrap()
        .execute(serde_json::json!({"query": "one"}))
        .unwrap();
    assert_eq!(out[tole_core::provider::tool_specs::SELECT_ALL_KEY], true);
    assert!(out["note"].as_str().unwrap().contains("poisoned"));
}

#[test]
fn k_clamps_at_ten() {
    use serde_json::json;

    let idx = ToolDefSettings {
        mode: IndexMode::Local,
    }
    .index()
    .unwrap();
    // 12 tools all sharing the query words.
    let tools: Vec<_> = (0..12)
        .map(|i| {
            snap(
                &format!("t{i:02}"),
                "alpha beta tool",
                r#"{"properties": {}}"#,
            )
        })
        .collect();
    index_server(idx.as_ref(), "srv", &tools, "sha256:h1").unwrap();
    let mut reg = tole_core::tool::ToolRegistry::new();
    register_search_tools(idx.clone(), defs(&tools), &mut reg).unwrap();
    let tool = reg.get("search_tools").unwrap();
    let out = tool
        .execute(json!({"query": "alpha beta", "limit": 99}))
        .unwrap();
    assert_eq!(out["tools"].as_array().unwrap().len(), 10);
    let out = tool.execute(json!({"query": "alpha beta"})).unwrap();
    assert_eq!(out["tools"].as_array().unwrap().len(), 5);
}

#[test]
fn empty_query_or_roster_is_an_empty_result_plus_note_never_an_error() {
    use serde_json::json;

    // Empty roster.
    let idx = ToolDefSettings {
        mode: IndexMode::Local,
    }
    .index()
    .unwrap();
    let mut reg = tole_core::tool::ToolRegistry::new();
    register_search_tools(idx.clone(), Vec::new(), &mut reg).unwrap();
    let out = reg
        .get("search_tools")
        .unwrap()
        .execute(json!({"query": "anything"}))
        .unwrap();
    assert!(out["tools"].as_array().unwrap().is_empty());
    assert!(out["note"].is_string(), "one ledger note, not an error");
    // No match above the floor.
    index_server(
        idx.as_ref(),
        "srv",
        &[snap("t1", "unrelated words here", r#"{}"#)],
        "sha256:h1",
    )
    .unwrap();
    let out = reg
        .get("search_tools")
        .unwrap()
        .execute(json!({"query": "email message"}))
        .unwrap();
    assert!(out["tools"].as_array().unwrap().is_empty());
    assert!(out["note"].is_string());
    // An EMPTY QUERY is the model's input error (same as skills).
    assert!(reg
        .get("search_tools")
        .unwrap()
        .execute(json!({"query": "   "}))
        .is_err());
}

#[test]
fn server_revoke_clears_entries() {
    let idx = ToolDefSettings {
        mode: IndexMode::Local,
    }
    .index()
    .unwrap();
    index_server(
        idx.as_ref(),
        "a",
        &[snap("t1", "alpha beta", r#"{}"#)],
        "sha256:h1",
    )
    .unwrap();
    index_server(
        idx.as_ref(),
        "b",
        &[snap("t2", "alpha gamma", r#"{}"#)],
        "sha256:h1",
    )
    .unwrap();
    idx.remove_server("a").unwrap();
    let out = idx.search("alpha", &ToolDefFilter::default(), 10).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].server, "b");
}

#[test]
fn manifest_hash_change_replaces_entries() {
    let idx = ToolDefSettings {
        mode: IndexMode::Local,
    }
    .index()
    .unwrap();
    index_server(
        idx.as_ref(),
        "a",
        &[snap("t1", "alpha beta", r#"{}"#)],
        "sha256:h1",
    )
    .unwrap();
    // Lock change: remove + re-index with the new hash.
    idx.remove_server("a").unwrap();
    index_server(
        idx.as_ref(),
        "a",
        &[snap("t1", "alpha beta", r#"{}"#)],
        "sha256:h2",
    )
    .unwrap();
    let out = idx.search("alpha", &ToolDefFilter::default(), 10).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].manifest_hash, "sha256:h2");
}

/// Every exact name is returned, even past the limit, and the description
/// stays within what a provider accepts, however many tools there are.
#[test]
fn exact_names_are_all_returned_and_the_description_is_bounded() {
    let idx = ToolDefSettings {
        mode: IndexMode::Local,
    }
    .index()
    .unwrap();
    let tools: Vec<_> = (0..200)
        .map(|i| snap(&format!("tool_{i:03}"), "x", r#"{"properties": {}}"#))
        .collect();
    let mut reg = tole_core::tool::ToolRegistry::new();
    register_search_tools(idx, defs(&tools), &mut reg).unwrap();
    let tool = reg.get("search_tools").unwrap();

    let text = tool.summary();
    assert!(text.len() <= 1024, "{}", text.len());
    let named = text.matches("mcp_srv_tool_").count();
    assert!(named > 30, "{named}");
    assert!(
        text.ends_with(&format!(", and {} more", 200 - named)),
        "{text}"
    );

    let names: Vec<String> = (190..197).map(|i| format!("mcp_srv_tool_{i}")).collect();
    let out = tool
        .execute(serde_json::json!({"query": names.join(", ")}))
        .unwrap();
    let got: Vec<&str> = out["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(got, names);
}
