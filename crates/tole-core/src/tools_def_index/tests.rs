use super::*;

fn entry(server: &str, tool: &str, text: &str, hash: &str) -> ToolDefEntry {
    ToolDefEntry {
        server: server.into(),
        tool: tool.into(),
        text: text.into(),
        manifest_hash: hash.into(),
    }
}

fn index(entries: &[ToolDefEntry]) -> LocalToolDefIndex {
    let idx = LocalToolDefIndex::new();
    for e in entries {
        idx.upsert(e).unwrap();
    }
    idx
}

#[test]
fn exact_name_query_returns_that_tool_first() {
    let idx = index(&[
        entry("srv", "read_file", "read file contents path", "h1"),
        entry("srv", "write_file", "write file contents path", "h1"),
        entry("srv", "search_web", "search the web", "h1"),
    ]);
    let out = idx
        .search("read_file", &ToolDefFilter::default(), DEFAULT_RECALL_K)
        .unwrap();
    assert!(!out.is_empty());
    assert_eq!(out[0].tool, "read_file");
    assert_eq!(out[0].server, "srv");
    assert_eq!(out[0].manifest_hash, "h1");
}

#[test]
fn description_keywords_rank_relevant_above_irrelevant() {
    let idx = index(&[
        entry("a", "t1", "send an email message to a recipient", "h1"),
        entry("a", "t2", "list files in a directory", "h1"),
    ]);
    let out = idx
        .search("email message recipient", &ToolDefFilter::default(), 10)
        .unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].tool, "t1");
}

#[test]
fn k_clamps() {
    let idx = index(&[
        entry("a", "t1", "alpha beta gamma", "h1"),
        entry("a", "t2", "alpha beta delta", "h1"),
    ]);
    let out = idx.search("alpha", &ToolDefFilter::default(), 0).unwrap();
    assert!(out.is_empty());
    let out = idx.search("alpha", &ToolDefFilter::default(), 99).unwrap();
    assert_eq!(out.len(), 2);
}

#[test]
fn floor_drops_below_floor_candidates() {
    let idx = index(&[
        entry("a", "t1", "alpha beta gamma delta", "h1"),
        entry("a", "t2", "alpha", "h1"),
    ]);
    // Query of 4 words: t1 hits all 4 (score 1.0), t2 hits 1 (0.25).
    let out = idx
        .search("alpha beta gamma delta", &ToolDefFilter { floor: 0.5 }, 10)
        .unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].tool, "t1");
}

#[test]
fn remove_server_clears_only_that_server() {
    let idx = index(&[
        entry("a", "t1", "alpha beta", "h1"),
        entry("b", "t2", "alpha gamma", "h1"),
    ]);
    idx.remove_server("a").unwrap();
    let out = idx.search("alpha", &ToolDefFilter::default(), 10).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].server, "b");
}

#[test]
fn candidates_expose_no_text() {
    // The no-text invariant, at type level: a candidate is ids +
    // score only. Constructing one from the entry's text field is a
    // compile error, so this test pins the shape by inspection.
    let c = ToolDefCandidate {
        server: "a".into(),
        tool: "t1".into(),
        manifest_hash: "h".into(),
        score: 1.0,
    };
    assert_eq!(
        (c.server.as_str(), c.tool.as_str(), c.manifest_hash.as_str()),
        ("a", "t1", "h")
    );
    // Field set is exactly {server, tool, manifest_hash, score}: no
    // description/schema field could exist at this size. The exact byte
    // size is layout-dependent (String = 24 bytes, struct alignment 8
    // pads the f32), so assert the size fits exactly those four fields
    // and no more: three Strings plus at most one aligned f32.
    let four_fields_max = 3 * std::mem::size_of::<String>()
        + std::mem::size_of::<f32>()
        + (std::mem::align_of::<String>() - std::mem::size_of::<f32>());
    let four_fields_min = 3 * std::mem::size_of::<String>() + std::mem::size_of::<f32>();
    let size = std::mem::size_of::<ToolDefCandidate>();
    assert!(
        size >= four_fields_min && size <= four_fields_max,
        "ToolDefCandidate size {size} does not match exactly the four fields \
             (min {four_fields_min}, max {four_fields_max}); a text field would exceed it"
    );
}

#[test]
fn query_over_cap_is_truncated() {
    let long = "a".repeat(MAX_QUERY_CHARS + 50);
    let text = "a".repeat(MAX_QUERY_CHARS);
    let idx = index(&[entry("a", "tool_one", &text, "h1")]);
    // The cap applies in clean_query: the long query still works and
    // is clamped, not an error.
    let q = clean_query(&long).unwrap();
    assert_eq!(q.chars().count(), MAX_QUERY_CHARS);
    let out = idx.search(&long, &ToolDefFilter::default(), 10).unwrap();
    assert!(!out.is_empty());
    // An empty or flag-shaped query is an error, same as skills.
    assert!(clean_query("   ").is_err());
    assert!(clean_query("-x").is_err());
}

#[test]
fn manifest_hash_change_replaces_the_entry() {
    let idx = index(&[entry("a", "t1", "alpha beta", "h1")]);
    idx.upsert(&entry("a", "t1", "alpha beta", "h2")).unwrap();
    let out = idx.search("alpha", &ToolDefFilter::default(), 10).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].manifest_hash, "h2");
}
