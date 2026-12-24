use super::*;
use crate::entry::EntryType;
use serde_json::json;

fn spec(n: &str) -> Value {
    json!({"type": "function", "function": {"name": n, "description": n, "parameters": {}}})
}

fn entry(id: &str, parent: Option<&str>, kind: &'static str, payload: Value) -> Entry {
    Entry {
        id: id.into(),
        parent_id: parent.map(Into::into),
        seq: 0,
        kind: EntryType::new(kind),
        payload,
        timestamp: 0,
    }
}

fn call(id: &str, tool: &str, output: Value) -> [Entry; 2] {
    [
        entry(id, None, "intent", json!({"tool": tool, "input": {}})),
        entry(
            &format!("{id}-r"),
            Some(id),
            "tool_result",
            json!({ "output": output }),
        ),
    ]
}

fn found(names: &[&str]) -> Value {
    let hits: Vec<Value> = names.iter().map(|n| json!({ "name": n })).collect();
    json!({ "tools": hits })
}

fn specs() -> ToolSpecs {
    ToolSpecs::new(
        vec![spec("read_file"), spec(SEARCH_TOOLS)],
        vec![spec("mcp_a"), spec("mcp_b"), spec("mcp_c")],
    )
}

fn names(s: &ToolSpecs, t: &[Entry]) -> Vec<String> {
    s.for_transcript(t)
        .into_iter()
        .map(|v| name(v).to_string())
        .collect()
}

#[test]
fn selected_tools_are_appended_in_selection_order_and_only_once() {
    let s = specs();
    assert_eq!(names(&s, &[]), ["read_file", SEARCH_TOOLS]);
    let mut t = call("1", SEARCH_TOOLS, found(&["mcp_c"])).to_vec();
    assert_eq!(names(&s, &t), ["read_file", SEARCH_TOOLS, "mcp_c"]);
    t.extend(call("2", "mcp_c", json!({"ok": true})));
    t.extend(call("3", SEARCH_TOOLS, found(&["mcp_a", "mcp_c", "gone"])));
    let all = names(&s, &t);
    assert_eq!(all, ["read_file", SEARCH_TOOLS, "mcp_c", "mcp_a"]);
}

/// Every request's list is a prefix of the next one's.
#[test]
fn the_list_only_grows_at_its_end() {
    let s = specs();
    let mut t = Vec::new();
    let mut last: Vec<String> = names(&s, &t);
    for (i, pick) in ["mcp_b", "mcp_a", "mcp_b", "mcp_c"].iter().enumerate() {
        for e in call(&i.to_string(), SEARCH_TOOLS, found(&[pick])) {
            t.push(e);
            let now = names(&s, &t);
            assert!(now.starts_with(&last), "{last:?} -> {now:?}");
            last = now;
        }
    }
    assert_eq!(last.len(), 5);
}

#[test]
fn a_tool_called_by_name_is_selected() {
    let t = call("1", "mcp_b", json!({"ok": true}));
    assert_eq!(names(&specs(), &t), ["read_file", SEARCH_TOOLS, "mcp_b"]);
}

#[test]
fn an_index_failure_selects_everything() {
    let t = call("1", SEARCH_TOOLS, json!({"tools": [], "all": true}));
    assert_eq!(names(&specs(), &t).len(), 5);
}

/// Another tool's output (a web page, a file) cannot select.
#[test]
fn only_a_search_tools_result_selects() {
    let mut t = call("1", "read_file", found(&["mcp_a"])).to_vec();
    t.push(entry(
        "2",
        None,
        "tool_result",
        json!({"output": {"all": true}}),
    ));
    assert_eq!(names(&specs(), &t), ["read_file", SEARCH_TOOLS]);
}

#[test]
fn a_plain_list_is_sent_as_it_is() {
    let plain = vec![spec("b"), spec("a")];
    let s = ToolSpecs::from(plain.clone());
    let t = call("1", SEARCH_TOOLS, json!({"all": true}));
    assert_eq!(json!(s.for_transcript(&t)), json!(plain));
}

#[test]
fn a_changed_selection_is_reported_once() {
    let mut s = specs();
    let t = call("1", SEARCH_TOOLS, found(&["mcp_a"]));
    assert!(!s.changed(&[]));
    assert!(s.changed(&t));
    assert!(!s.changed(&t));
}
