use super::*;

/// Issue #232 regression: each response's usage/reasoning stand
/// alone ON THE SAME PROVIDER. A tool-call step (early return) must
/// not inherit the previous response's values, and a step whose
/// gateway omits the usage chunk must CLEAR it (the durable ledger
/// gets nothing for that step, not the previous step's numbers).
#[test]
fn tool_call_step_sets_fresh_reasoning_and_usage_per_response() {
    let url = serve_stream_seq(vec![
        // Response 1: text final — reasoning + usage recorded.
        concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\"first thought\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":2,\"total_tokens\":3}}\n\n",
            "data: [DONE]\n\n",
        )
        .to_string(),
        // Response 2: tool-call step — its own reasoning + usage.
        concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\"second thought\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"echo\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":6,\"total_tokens\":11}}\n\n",
            "data: [DONE]\n\n",
        )
        .to_string(),
        // Response 3: gateway omits the usage chunk → ledger cleared.
        concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        )
        .to_string(),
    ]);
    // ONE provider for all three responses: the stale-state carry-
    // over under test only exists between calls on the same
    // instance (cora review: fresh providers made the old version
    // of this test pass even without the fix).
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"));

    assert!(matches!(
        p.complete(&[]).unwrap(),
        ProviderOutput::Final { .. }
    ));
    assert_eq!(p.last_reasoning().unwrap(), "first thought");
    assert_eq!(p.last_usage().unwrap()["prompt_tokens"], json!(1));

    assert!(matches!(
        p.complete(&[]).unwrap(),
        ProviderOutput::ToolCall { .. }
    ));
    assert_eq!(
        p.last_reasoning().unwrap(),
        "second thought",
        "the tool-call step's OWN reasoning is surfaced (no sink attached)"
    );
    assert_eq!(
        p.last_usage().unwrap()["prompt_tokens"],
        json!(5),
        "usage is this step's, not the previous response's"
    );

    assert!(matches!(
        p.complete(&[]).unwrap(),
        ProviderOutput::Final { .. }
    ));
    assert!(
        p.last_usage().is_none(),
        "omitted usage must reset, not leak the previous response's"
    );
    assert!(
        p.last_reasoning().is_none(),
        "no reasoning in this response — must not show the previous one"
    );
}

/// Issue #232: with a reasoning sink attached, the deltas WERE the
/// emission — a tool-call step leaves last_reasoning None (no
/// double emission), mirroring the text path.
#[test]
fn tool_call_step_with_reasoning_sink_leaves_reasoning_none() {
    let capture = Arc::new(Mutex::new(String::new()));
    let url = serve_stream(
        concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\"think part\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"echo\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: [DONE]\n\n",
        )
        .to_string(),
        Arc::clone(&capture),
    );
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"));
    let fired: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let r_sink = Arc::clone(&fired);
    p = p.with_delta_sinks(
        None,
        Some(Arc::new(move |r: &str| {
            r_sink.lock().unwrap().push(format!("think:{r}"))
        })),
    );
    assert!(matches!(
        p.complete(&[]).unwrap(),
        ProviderOutput::ToolCall { .. }
    ));
    assert_eq!(*fired.lock().unwrap(), vec!["think:think part"]);
    assert!(p.last_reasoning().is_none(), "deltas already delivered");
}

// ---- Issue #211: wire stats --------------------------------------

fn user_entry(id: &str, text: &str) -> Entry {
    Entry {
        id: id.into(),
        parent_id: None,
        seq: 0,
        kind: EntryType::new(EntryType::MESSAGE),
        payload: json!({ "role": "user", "text": text }),
        timestamp: 0,
    }
}

fn two_tool_specs() -> Vec<Value> {
    vec![
        json!({"type":"function","function":{"name":"a","description":"d","parameters":{}}}),
        json!({"type":"function","function":{"name":"b","description":"d","parameters":{}}}),
    ]
}

#[test]
fn wire_stats_known_transcript_has_exact_numbers() {
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x/v1", "m", "k"))
        .with_system_prompt("You are tole.")
        .with_tool_specs(two_tool_specs());
    let body = p.request_body(&[user_entry("e1", "hi")]);
    let w = wire_stats(&body);
    let tools_literal = r#"[{"function":{"description":"d","name":"a","parameters":{}},"type":"function"},{"function":{"description":"d","name":"b","parameters":{}},"type":"function"}]"#;
    assert_eq!(w.system_chars, 13);
    assert_eq!(w.tools_chars, tools_literal.chars().count() as u64);
    assert_eq!(w.history_chars, 30);
    assert_eq!(w.messages, 2);
    assert_eq!(
        w.to_value(),
        json!({"system_chars": 13, "tools_chars": tools_literal.chars().count(),
               "history_chars": 30, "messages": 2})
    );
}

#[test]
fn wire_stats_does_not_touch_the_body() {
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x/v1", "m", "k"))
        .with_system_prompt("s")
        .with_tool_specs(two_tool_specs());
    let body = p.request_body(&[user_entry("e1", "hi")]);
    let before = body.to_string();
    let _ = wire_stats(&body);
    assert_eq!(body.to_string(), before);
}

/// Wire unchanged (#211): the body that really goes over the socket,
/// minus the streaming envelope, is byte-identical to `request_body`;
/// and the stored stats equal `wire_stats` of that same body.
#[test]
fn complete_sends_request_body_unchanged_and_reports_its_stats() {
    let capture = Arc::new(Mutex::new(String::new()));
    let url = serve_stream(
        concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\n",
            "data: [DONE]\n\n",
        )
        .to_string(),
        Arc::clone(&capture),
    );
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"))
        .with_streaming(true)
        .with_system_prompt("You are tole.")
        .with_tool_specs(two_tool_specs());
    let transcript = vec![user_entry("e1", "hi")];
    let expected = p.request_body(&transcript);
    p.complete(&transcript).unwrap();
    let raw = capture.lock().unwrap().clone();
    let sent = raw.split_once("\r\n\r\n").unwrap().1;
    let mut sent: Value = serde_json::from_str(sent).unwrap();
    let obj = sent.as_object_mut().unwrap();
    assert_eq!(obj.remove("stream"), Some(json!(true)));
    assert!(obj.remove("stream_options").is_some());
    assert_eq!(
        sent.to_string(),
        expected.to_string(),
        "wire body must be unchanged"
    );
    assert_eq!(
        p.last_wire_stats().unwrap(),
        wire_stats(&expected).to_value()
    );
}

/// Per-call semantics: each call reports ITS request's numbers, and
/// a call that fails leaves no stale numbers from the previous one
/// reachable as this step's.
#[test]
fn wire_stats_are_per_call_not_carried_over() {
    let url = serve_stream_seq(vec![
        "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\ndata: [DONE]\n\n".to_string(),
        "data: {\"choices\":[{\"delta\":{\"content\":\"b\"}}]}\n\ndata: [DONE]\n\n".to_string(),
    ]);
    let mut p = OpenAiProvider::new(OpenAiConfig::new(url, "m", "sk-test"));
    assert!(p.last_wire_stats().is_none(), "nothing before any call");
    p.complete(&[user_entry("e1", "hi")]).unwrap();
    let first = p.last_wire_stats().unwrap();
    p.complete(&[user_entry("e1", "hi"), user_entry("e2", "more text here")])
        .unwrap();
    let second = p.last_wire_stats().unwrap();
    assert_eq!(first["messages"], json!(1));
    assert_eq!(second["messages"], json!(2));
    assert!(second["history_chars"].as_u64() > first["history_chars"].as_u64());
}
