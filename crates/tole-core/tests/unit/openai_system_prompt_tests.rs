//! The system prompt on the wire (a child module of `provider::openai`, kept in `tests/unit` for the size guard).

use super::*;
use crate::entry::{Entry, EntryType};
use serde_json::json;

fn msg(role: &str, text: &str) -> Entry {
    Entry {
        id: "e".into(),
        parent_id: None,
        seq: 0,
        kind: EntryType::new(EntryType::MESSAGE),
        payload: json!({ "role": role, "text": text }),
        timestamp: 0,
    }
}

#[test]
fn system_prompt_prepended_when_set() {
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x/v1", "m", "k"))
        .with_system_prompt("you are cora");
    let body = p.request_body(&[msg("user", "hi")]);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0]["role"], json!("system"));
    assert_eq!(msgs[0]["content"], json!("you are cora"));
}

#[test]
fn no_system_message_when_unset() {
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x/v1", "m", "k"));
    let body = p.request_body(&[msg("user", "hi")]);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0]["role"], json!("user"));
}

#[test]
fn max_tokens_is_sent_only_when_set() {
    let p = OpenAiProvider::new(OpenAiConfig::new("https://x/v1", "m", "k"));
    let plain = p.request_body(&[msg("user", "hi")]);
    assert!(plain.get("max_tokens").is_none());
    let p = p.with_max_tokens(256);
    let mut capped = p.request_body(&[msg("user", "hi")]);
    assert_eq!(capped["max_tokens"], json!(256));
    capped.as_object_mut().unwrap().remove("max_tokens");
    assert_eq!(capped, plain, "nothing else changes");
}
