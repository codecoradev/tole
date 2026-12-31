use super::*;

#[test]
fn request_body_redacts_api_key_from_message_text() {
    // E11: a user message that accidentally quotes the API key must
    // never reach the provider in cleartext.
    let key = "sk-super-secret-123";
    let cfg = OpenAiConfig::new("https://x.example/v1", "m", key);
    let p = OpenAiProvider::new(cfg);
    let transcript = vec![msg(
        "e1",
        "user",
        "my key is sk-super-secret-123 please help",
    )];
    let body = p.request_body(&transcript);
    let serialized = body.to_string();
    assert!(
        !serialized.contains(key),
        "api key leaked in request body: {serialized}"
    );
    assert!(
        serialized.contains("«TOLE_API_KEY»"),
        "redaction marker missing: {serialized}"
    );
}

#[test]
fn request_body_redacts_api_key_from_tool_call_arguments() {
    // E11 (scan 2026-10-28): the replayed intent's arguments are wire
    // text too.
    let key = "sk-super-secret-789";
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x.example/v1", "m", key));
    let mut intent = msg("intent_1", "assistant", "");
    intent.kind = EntryType::new("intent");
    intent.payload = json!({
        "tool": "write_file",
        "input": { "path": ".env", "content": "KEY=sk-super-secret-789" }
    });
    let body = p.request_body(&[intent]);
    let args = body["messages"][0]["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .unwrap();
    assert!(!args.contains(key), "api key leaked in arguments: {args}");
    assert!(args.contains("«TOLE_API_KEY»"), "{args}");
}

#[test]
fn request_body_keeps_durable_log_text_untouched() {
    // request_body redacts a copy: the entries passed in are never
    // mutated (since #596 the log itself already holds the redacted form).
    let key = "sk-super-secret-456";
    let cfg = OpenAiConfig::new("https://x.example/v1", "m", key);
    let p = OpenAiProvider::new(cfg);
    let original = msg("e1", "user", "key: sk-super-secret-456");
    let transcript = vec![original.clone()];
    let _ = p.request_body(&transcript);
    assert_eq!(
        transcript[0].payload["text"],
        json!("key: sk-super-secret-456"),
        "request_body never mutates its input"
    );
}

#[test]
fn request_body_keeps_tool_arguments_valid_json_when_a_secret_is_a_number() {
    // #595 review: text redaction of the serialized arguments turned
    // `{"pin":12345678}` into `{"pin":«PIN_SECRET»}`, invalid JSON.
    let set = crate::secrets::SecretSet::collect(
        [("PIN_SECRET".to_string(), "12345678".to_string())],
        std::iter::empty(),
    );
    let p = OpenAiProvider::new(OpenAiConfig::new(
        "https://x/v1",
        "m",
        "sk-super-secret-123",
    ))
    .with_secrets(&set);
    let mut intent = msg("intent_1", "assistant", "");
    intent.kind = EntryType::new("intent");
    intent.payload = json!({ "tool": "t", "input": { "pin": 12345678 } });
    let mut result = msg("r1", "assistant", "");
    result.kind = EntryType::new("tool_result");
    result.parent_id = Some("intent_1".into());
    result.payload = json!({ "output": { "echo": 12345678 } });
    let body = p.request_body(&[intent, result]);
    let args = body["messages"][0]["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .unwrap();
    let parsed: Value = serde_json::from_str(args).expect("arguments stay valid JSON");
    assert_eq!(parsed, json!({ "pin": "«PIN_SECRET»" }));
    let tool = body["messages"][1]["content"].as_str().unwrap();
    assert!(tool.contains(r#"{"echo":"«PIN_SECRET»"}"#), "{tool}");
    assert!(!body.to_string().contains("12345678"));
}

#[test]
fn request_body_redacts_every_known_secret_at_every_wire_field() {
    // #595: not only the provider key: any secret of the injected set,
    // in its raw and base64 forms, in the system prompt, message text,
    // tool arguments and tool results.
    let other = "mcp-tok-0123456789abcdef";
    let set = crate::secrets::SecretSet::collect(
        [("TOLE_MCP_X_TOKEN".to_string(), other.to_string())],
        std::iter::empty(),
    );
    let p = OpenAiProvider::new(OpenAiConfig::new(
        "https://u:pw-in-the-url-1@x.example/v1",
        "m",
        "sk-super-secret-123",
    ))
    .with_secrets(&set)
    .with_system_prompt(format!("system knows {other}"));
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(other);
    let mut intent = msg("intent_1", "assistant", "");
    intent.kind = EntryType::new("intent");
    intent.payload = json!({ "tool": "mcp_x_call", "input": { "q": other } });
    let mut result = msg("r1", "assistant", "");
    result.kind = EntryType::new("tool_result");
    result.parent_id = Some("intent_1".into());
    result.payload = json!({ "output": { "basic": b64, "key": "sk-super-secret-123" } });
    let transcript = vec![
        msg("e1", "user", &format!("{other} and pw-in-the-url-1")),
        intent,
        result,
    ];
    let wire = p.request_body(&transcript).to_string();
    for leaked in [
        other,
        b64.trim_end_matches('='),
        "sk-super-secret-123",
        "pw-in-the-url-1",
    ] {
        assert!(!wire.contains(leaked), "{leaked} leaked: {wire}");
    }
    assert_eq!(wire.matches("«TOLE_MCP_X_TOKEN»").count(), 4, "{wire}");
    assert!(wire.contains("«TOLE_API_KEY»") && wire.contains("«TOLE_BASE_URL_PASSWORD»"));
    // The provider key stays redacted even when the injected set is empty.
    let bare = OpenAiProvider::new(OpenAiConfig::new(
        "https://x/v1",
        "m",
        "sk-super-secret-123",
    ))
    .with_secrets(&crate::secrets::SecretSet::default());
    let wire = bare
        .request_body(&[msg("e1", "user", "sk-super-secret-123")])
        .to_string();
    assert!(!wire.contains("sk-super-secret-123"), "{wire}");
}
#[test]
fn user_message_with_a_missing_image_degrades_to_a_text_note() {
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x.example/v1", "m", "k"));
    let mut e = msg("e1", "user", "hi");
    e.payload["images"] =
        json!([{"path": "/nope/a.png", "mime": "image/png", "bytes": 1, "fnv1a64": "0"}]);
    let body = p.request_body(&[e]);
    let parts = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(parts[0]["text"], json!("hi"));
    assert!(parts[1]["text"]
        .as_str()
        .unwrap()
        .contains("image unavailable"));
}

#[test]
fn an_image_only_user_message_sends_no_empty_text_part() {
    // #559: an ACP prompt may carry only an image block.
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x.example/v1", "m", "k"));
    let mut e = msg("e1", "user", "");
    e.payload["images"] =
        json!([{"path": "/nope/a.png", "mime": "image/png", "bytes": 1, "fnv1a64": "0"}]);
    let body = p.request_body(&[e]);
    let parts = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(parts.len(), 1, "{parts:?}");
    assert!(parts[0]["text"]
        .as_str()
        .unwrap()
        .contains("image unavailable"));
}
