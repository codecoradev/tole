use super::*;
use crate::entry::{Entry, EntryType};
use serde_json::json;

fn msg(id: &str, role: &str, text: &str) -> Entry {
    Entry {
        id: id.into(),
        parent_id: None,
        seq: 0,
        kind: EntryType::new(EntryType::MESSAGE),
        payload: json!({ "role": role, "text": text }),
        timestamp: 0,
    }
}

fn state() -> Entry {
    Entry {
        id: "s1".into(),
        parent_id: None,
        seq: 0,
        kind: EntryType::new("state"),
        payload: json!({ "pc": "Planning" }),
        timestamp: 0,
    }
}

#[test]
fn request_body_flattens_message_entries_in_order() {
    let cfg = OpenAiConfig::new("https://x.example/v1", "m", "k");
    let p = OpenAiProvider::new(cfg);
    let transcript = vec![
        msg("e1", "user", "hello"),
        msg("e2", "assistant", "hi there"),
        msg("e3", "user", "do a thing"),
    ];
    let body = p.request_body(&transcript);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[0]["role"], json!("user"));
    assert_eq!(msgs[0]["content"], json!("hello"));
    assert_eq!(msgs[2]["content"], json!("do a thing"));
    assert_eq!(body["model"], json!("m"));
}

#[test]
fn request_body_skips_unknown_roles_and_state_records() {
    let cfg = OpenAiConfig::new("https://x.example/v1", "m", "k");
    let p = OpenAiProvider::new(cfg);
    // Unknown chat roles and state records stay log-only.
    let transcript = vec![msg("e10", "wizard", "unknown role"), state()];
    let body = p.request_body(&transcript);
    assert_eq!(
        body["messages"].as_array().map(|a| a.len()),
        Some(0),
        "unknown roles and state records must be filtered out"
    );
}

#[test]
fn request_body_flattens_intent_and_result_to_tool_wire() {
    // E4.5: intent → assistant tool_calls (intent id as tool_call_id),
    // settlement → role:"tool" with the parent as tool_call_id.
    let cfg = OpenAiConfig::new("https://x.example/v1", "m", "k");
    let p = OpenAiProvider::new(cfg);
    let mut intent = msg("intent_5", "assistant", "");
    intent.kind = EntryType::new("intent");
    intent.payload = json!({ "tool": "read_file", "input": { "path": "Cargo.toml" } });
    let mut result = msg("e6", "tool", "");
    result.kind = EntryType::new("tool_result");
    result.parent_id = Some("intent_5".into());
    result.payload = json!({ "ok": true, "output": { "bytes": 42 } });
    let mut err = msg("e7", "tool", "");
    err.kind = EntryType::new("error");
    err.parent_id = Some("intent_5".into());
    err.payload = json!({ "ok": false, "error": "boom" });
    let body = p.request_body(&[intent.clone(), result, intent, err]);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 4);
    // intent → assistant tool_calls
    assert_eq!(msgs[0]["role"], json!("assistant"));
    assert_eq!(msgs[0]["tool_calls"][0]["id"], json!("intent_5"));
    assert_eq!(
        msgs[0]["tool_calls"][0]["function"]["name"],
        json!("read_file")
    );
    assert_eq!(
        msgs[0]["tool_calls"][0]["function"]["arguments"],
        json!(r#"{"path":"Cargo.toml"}"#)
    );
    // settlement → role: tool with parent id (content is fenced for
    // injection defense — the raw payload is inside the markers)
    assert_eq!(msgs[1]["role"], json!("tool"));
    assert_eq!(msgs[1]["tool_call_id"], json!("intent_5"));
    let fenced = msgs[1]["content"].as_str().unwrap();
    assert!(fenced.starts_with(super::TOOL_RESULT_BEGIN));
    assert!(fenced.ends_with(super::TOOL_RESULT_END));
    assert!(fenced.contains(r#"{"bytes":42}"#));
    // error settlement also becomes a tool message (with error payload)
    assert_eq!(msgs[3]["role"], json!("tool"));
    assert_eq!(msgs[3]["tool_call_id"], json!("intent_5"));
    assert!(msgs[3]["content"].as_str().unwrap().contains("boom"));
}

fn intent(id: &str, tool: &str, batch: bool) -> Entry {
    let mut e = msg(id, "assistant", "");
    e.kind = EntryType::new("intent");
    e.payload = json!({ "tool": tool, "input": { "p": id }, "replay": "idempotent" });
    if batch {
        e.payload["batch"] = json!(true);
    }
    e
}

fn settled(id: &str, parent: &str) -> Entry {
    let mut e = msg(id, "tool", "");
    e.kind = EntryType::new("tool_result");
    e.parent_id = Some(parent.into());
    e.payload = json!({ "ok": true, "output": { "from": parent } });
    e
}

#[test]
fn a_batch_flattens_to_one_assistant_message_with_results_in_call_order() {
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x.example/v1", "m", "k"));
    let body = p.request_body(&[
        intent("i1", "read_file", false),
        settled("r1", "i1"),
        intent("i2", "read_file", true),
        settled("r2", "i2"),
        intent("i3", "grep", true),
        settled("r3", "i3"),
    ]);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 4, "1 assistant + 3 tool messages: {msgs:?}");
    let calls = msgs[0]["tool_calls"].as_array().unwrap();
    let ids: Vec<_> = calls.iter().map(|c| c["id"].clone()).collect();
    assert_eq!(ids, vec![json!("i1"), json!("i2"), json!("i3")]);
    let tool_ids: Vec<_> = msgs[1..]
        .iter()
        .map(|m| m["tool_call_id"].clone())
        .collect();
    assert_eq!(tool_ids, ids);
    assert!(msgs[1..].iter().all(|m| m["role"] == json!("tool")));
}

#[test]
fn consecutive_unmarked_intents_stay_separate_assistant_messages() {
    // History written before batches (or one call per response) must
    // flatten byte-identically: cache-prefix stability.
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x.example/v1", "m", "k"));
    let body = p.request_body(&[
        intent("i1", "read_file", false),
        settled("r1", "i1"),
        intent("i2", "read_file", false),
        settled("r2", "i2"),
    ]);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs[0]["tool_calls"].as_array().unwrap().len(), 1);
    assert_eq!(msgs[2]["tool_calls"].as_array().unwrap().len(), 1);
}

#[test]
fn a_batch_member_without_a_prior_assistant_call_starts_its_own_message() {
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x.example/v1", "m", "k"));
    let body = p.request_body(&[intent("i2", "read_file", true), settled("r2", "i2")]);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0]["tool_calls"].as_array().unwrap().len(), 1);
}

#[test]
fn parse_completion_extras_keep_model_order_and_stop_at_a_malformed_call() {
    let resp = json!({ "choices": [{ "message": { "tool_calls": [
        { "function": { "name": "a", "arguments": "{\"x\":1}" } },
        { "function": { "name": "b", "arguments": "{\"x\":2}" } },
        { "function": { "name": "c", "arguments": { "x": 3 } } },
        { "function": { "name": "d", "arguments": "{oops" } },
        { "function": { "name": "e", "arguments": "{}" } },
    ] } }] });
    assert!(matches!(
        OpenAiProvider::parse_completion(&resp),
        Ok(ProviderOutput::ToolCall { .. })
    ));
    assert_eq!(
        OpenAiProvider::extra_calls(&resp),
        vec![
            ("b".to_string(), json!({"x": 2})),
            ("c".to_string(), json!({"x": 3}))
        ]
    );
    // A malformed FIRST call means no batch at all.
    let bad_first = json!({ "choices": [{ "message": { "tool_calls": [
        { "function": { "name": "a", "arguments": "{oops" } },
        { "function": { "name": "b", "arguments": "{}" } },
    ] } }] });
    assert!(OpenAiProvider::extra_calls(&bad_first).is_empty());
}

#[test]
fn streaming_exposes_the_calls_after_the_first_as_extras() {
    let sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"a\",\"arguments\":\"{\\\"x\\\":1}\"}},{\"index\":1,\"id\":\"c2\",\"function\":{\"name\":\"b\",\"arguments\":\"{\\\"x\\\"\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\":2}\"}}]}}]}\n\n",
        "data: [DONE]\n\n",
    );
    let mut p = OpenAiProvider::new(OpenAiConfig::new("https://x.example/v1", "m", "k"));
    let out = p.complete_streaming(std::io::Cursor::new(sse)).unwrap();
    assert!(matches!(out, ProviderOutput::ToolCall { ref tool, .. } if tool == "a"));
    assert_eq!(
        p.last_extra_tool_calls(),
        vec![("b".to_string(), json!({"x": 2}))]
    );
}

#[test]
fn request_body_sends_tools_when_specs_present() {
    let cfg = OpenAiConfig::new("https://x.example/v1", "m", "k");
    let spec = json!({
        "type": "function",
        "function": {
            "name": "read_file",
            "description": "read_file (read-only)",
            "parameters": { "type": "object", "properties": {} },
        },
    });
    let with = OpenAiProvider::new(cfg.clone()).with_tool_specs(vec![spec]);
    let body = with.request_body(&[]);
    assert_eq!(body["tools"].as_array().map(Vec::len), Some(1));
    let without = OpenAiProvider::new(cfg).request_body(&[]);
    assert!(without.get("tools").is_none());
}

#[test]
fn parse_completion_prefers_tool_calls_over_text() {
    let resp = json!({
        "choices": [{
            "message": {
                "content": "I will call a tool",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "read_file",
                        "arguments": "{\"path\":\"Cargo.toml\"}",
                    },
                }],
            },
        }],
    });
    let out = OpenAiProvider::parse_completion(&resp).unwrap();
    match out {
        ProviderOutput::ToolCall { tool, input } => {
            assert_eq!(tool, "read_file");
            assert_eq!(input["path"], json!("Cargo.toml"));
        }
        other => panic!("expected ToolCall, got {other:?}"),
    }
}

#[test]
fn parse_completion_missing_arguments_is_invalid_not_empty() {
    // Issue #83: a missing/null/blank `arguments` field is a malformed
    // tool call. It must surface as InvalidToolArgs (the model sees the
    // error and retries well-formed) — never silently run with empty
    // input, which looped the old `{}` substitution into the guard.
    for resp in [
        json!({ "choices": [{ "message": { "tool_calls": [
            { "id": "c1", "type": "function", "function": { "name": "write_file" } },
        ] } }] }),
        json!({ "choices": [{ "message": { "tool_calls": [
            { "id": "c2", "type": "function",
              "function": { "name": "write_file", "arguments": null } },
        ] } }] }),
        json!({ "choices": [{ "message": { "tool_calls": [
            { "id": "c3", "type": "function",
              "function": { "name": "write_file", "arguments": "   " } },
        ] } }] }),
    ] {
        let out = OpenAiProvider::parse_completion(&resp).unwrap();
        match out {
            ProviderOutput::InvalidToolArgs { tool, reason, .. } => {
                assert_eq!(tool, "write_file");
                assert!(reason.contains("missing arguments"), "reason: {reason}");
            }
            other => panic!("expected InvalidToolArgs, got {other:?}"),
        }
    }
    // Object-shaped arguments (some gateways) still parse through.
    let obj = json!({ "choices": [{ "message": { "tool_calls": [
        { "id": "c4", "type": "function",
          "function": { "name": "write_file", "arguments": { "path": "x.txt" } } },
    ] } }] });
    match OpenAiProvider::parse_completion(&obj).unwrap() {
        ProviderOutput::ToolCall { tool, input } => {
            assert_eq!(tool, "write_file");
            assert_eq!(input["path"], json!("x.txt"));
        }
        other => panic!("expected ToolCall, got {other:?}"),
    }
}

#[test]
fn parse_completion_handles_text_only_and_malformed() {
    // Text-only: Final.
    let text = json!({ "choices": [{ "message": { "content": "done" } }] });
    assert!(matches!(
        OpenAiProvider::parse_completion(&text).unwrap(),
        ProviderOutput::Final { .. }
    ));
    // No choices → malformed.
    assert!(OpenAiProvider::parse_completion(&json!({})).is_err());
    // Tool call missing function.name → malformed.
    let bad = json!({ "choices": [{ "message": { "tool_calls": [{ "id": "x" }] } }] });
    assert!(OpenAiProvider::parse_completion(&bad).is_err());
    // Empty content and no tool calls → the same error as a stream (#478).
    let empty = json!({ "choices": [{ "message": { "content": "" } }] });
    assert_eq!(
        OpenAiProvider::parse_completion(&empty).unwrap_err().0,
        EMPTY_COMPLETION
    );
    // Empty tool_calls array + content → Final by content.
    let empty_calls = json!({
        "choices": [{ "message": { "content": "hi", "tool_calls": [] } }],
    });
    assert!(matches!(
        OpenAiProvider::parse_completion(&empty_calls).unwrap(),
        ProviderOutput::Final { .. }
    ));
}

#[path = "openai_transcript_more_tests.rs"]
mod more;
