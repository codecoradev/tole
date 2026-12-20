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
    register_search_tools(idx.clone(), &mut reg).unwrap();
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
fn search_tools_returns_ids_only_no_schema_text() {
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
    register_search_tools(idx.clone(), &mut reg).unwrap();
    let out = reg
        .get("search_tools")
        .unwrap()
        .execute(json!({"query": "SECRETWORD SECRETDESC SECRETPARAM"}))
        .unwrap();
    let s = out.to_string();
    assert!(
        !s.contains("SECRETDESC"),
        "output must not carry description text"
    );
    assert!(
        !s.contains("SECRETPARAM"),
        "output must not carry schema text"
    );
    assert!(s.contains("SECRETWORD_tool"), "the tool id is the hit");
    assert!(out["tools"][0]["score"].is_number());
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
    register_search_tools(idx.clone(), &mut reg).unwrap();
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
    register_search_tools(idx.clone(), &mut reg).unwrap();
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
    remove_server(idx.as_ref(), "a").unwrap();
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
    remove_server(idx.as_ref(), "a").unwrap();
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
