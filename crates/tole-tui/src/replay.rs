//! Session replay (#1524): the bounded tail of a session log as
//! [`ReplayLine`] data. When the host switches the session (`/new`,
//! `/resume`, `/fork`, `/tree`), it hands this tail to the UI, which renders
//! it into the transcript as committed scrollback (`app/replay.rs`) — the
//! lines describe what happened, nothing is re-run. The mapping lives in
//! this crate because the one-line tool summary is its own wording
//! ([`tool_line`]).

use std::collections::HashMap;

use serde_json::Value;
use tole_core::entry::{Entry, EntryType};

use crate::{tool_line, ReplayLine};

/// Replay lines shown at most: a tail, not a transcript.
const TAIL: usize = 20;

/// The bounded tail of `entries`, oldest first: user prompts, assistant
/// answers and one-line tool summaries (`▸ tool arg`, `✗` when the call
/// failed). An intent without a recorded result — a parked turn — is not
/// settled and is left out; messages with no text are too.
pub fn replay_tail(entries: &[Entry]) -> Vec<ReplayLine> {
    // Verdict per intent id, from the result or error recorded under it.
    let mut verdict: HashMap<&str, bool> = HashMap::new();
    for e in entries {
        let Some(parent) = e.parent_id.as_deref() else {
            continue;
        };
        match e.kind.as_str() {
            EntryType::TOOL_RESULT => {
                verdict.insert(
                    parent,
                    e.payload.get("ok").and_then(Value::as_bool).unwrap_or(true),
                );
            }
            EntryType::ERROR => {
                verdict.insert(parent, false);
            }
            _ => {}
        }
    }
    let mut lines: Vec<ReplayLine> = Vec::new();
    for e in entries.iter().rev() {
        if lines.len() >= TAIL {
            break;
        }
        match e.kind.as_str() {
            EntryType::MESSAGE => {
                let Some(text) = e.payload["text"].as_str() else {
                    continue;
                };
                if text.trim().is_empty() {
                    continue;
                }
                let mut text = text.to_string();
                // A message carrying images (#559) says so, as /export does.
                for i in e.payload["images"].as_array().into_iter().flatten() {
                    text.push_str(&format!("\n[image: {}]", i["path"].as_str().unwrap_or("")));
                }
                match e.payload["role"].as_str().unwrap_or("") {
                    "user" => lines.push(ReplayLine::User(text)),
                    "assistant" => lines.push(ReplayLine::Text(text)),
                    _ => {}
                }
            }
            EntryType::INTENT => {
                let Some(&ok) = verdict.get(e.id.as_str()) else {
                    continue;
                };
                let summary = tool_line(
                    e.payload["tool"].as_str().unwrap_or("?"),
                    e.payload.get("input").unwrap_or(&Value::Null),
                );
                lines.push(ReplayLine::Tool { ok, summary });
            }
            _ => {}
        }
    }
    lines.reverse();
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(
        id: &str,
        parent: Option<&str>,
        kind: &'static str,
        payload: serde_json::Value,
    ) -> Entry {
        Entry {
            seq: 0,
            id: id.to_string(),
            parent_id: parent.map(str::to_string),
            kind: EntryType::new(kind),
            timestamp: 0,
            payload,
        }
    }

    #[test]
    fn messages_and_tools_become_the_live_lines() {
        let entries = vec![
            entry(
                "e1",
                None,
                EntryType::MESSAGE,
                json!({"role": "user", "text": "hello"}),
            ),
            entry(
                "e2",
                None,
                EntryType::MESSAGE,
                json!({"role": "assistant", "text": "hi\nthere"}),
            ),
            entry(
                "e3",
                None,
                EntryType::INTENT,
                json!({"tool": "write_file", "input": {"path": "out.txt"}}),
            ),
            entry(
                "e4",
                Some("e3"),
                EntryType::TOOL_RESULT,
                json!({"ok": true, "output": "wrote"}),
            ),
            entry(
                "e5",
                None,
                EntryType::INTENT,
                json!({"tool": "run_command", "input": {"command": "false"}}),
            ),
            entry("e6", Some("e5"), EntryType::ERROR, json!({"error": "boom"})),
        ];
        assert_eq!(
            replay_tail(&entries),
            vec![
                ReplayLine::User("hello".into()),
                ReplayLine::Text("hi\nthere".into()),
                ReplayLine::Tool {
                    ok: true,
                    summary: "▸ write_file out.txt".into(),
                },
                ReplayLine::Tool {
                    ok: false,
                    summary: "▸ run_command false".into(),
                },
            ]
        );
    }

    #[test]
    fn the_tail_is_bounded_and_keeps_the_newest() {
        let entries: Vec<Entry> = (1..=25)
            .map(|i| {
                entry(
                    &format!("e{i}"),
                    None,
                    EntryType::MESSAGE,
                    json!({"role": "user", "text": format!("m{i}")}),
                )
            })
            .collect();
        let lines = replay_tail(&entries);
        assert_eq!(lines.len(), 20);
        assert_eq!(lines.first(), Some(&ReplayLine::User("m6".into())));
        assert_eq!(lines.last(), Some(&ReplayLine::User("m25".into())));
    }

    #[test]
    fn an_unsettled_intent_and_empty_texts_are_not_shown_and_images_are_noted() {
        let entries = vec![
            entry(
                "e1",
                None,
                EntryType::MESSAGE,
                json!({"role": "user", "text": ""}),
            ),
            entry(
                "e2",
                None,
                EntryType::MESSAGE,
                json!({"role": "user", "text": "go", "images": [{"path": "shot.png"}]}),
            ),
            entry(
                "e3",
                None,
                EntryType::INTENT,
                json!({"tool": "write_file", "input": {"path": "out"}}),
            ),
        ];
        // The intent has no result under it (a parked turn): not settled, not
        // shown. The empty first message is skipped, the image is noted.
        assert_eq!(
            replay_tail(&entries),
            vec![ReplayLine::User("go\n[image: shot.png]".into())]
        );
    }

    #[test]
    fn a_failed_intent_keeps_its_verdict_at_the_edge_of_the_tail() {
        // The tail is cut between entries freely: results are never shown
        // without their intent, and an intent keeps the verdict of the
        // result recorded under it even when that result is outside the
        // tail.
        let mut entries: Vec<Entry> = (1..=19)
            .map(|i| {
                entry(
                    &format!("e{i}"),
                    None,
                    EntryType::MESSAGE,
                    json!({"role": "user", "text": format!("m{i}")}),
                )
            })
            .collect();
        entries.push(entry(
            "e20",
            None,
            EntryType::INTENT,
            json!({"tool": "write_file", "input": {"path": "out"}}),
        ));
        entries.push(entry(
            "e21",
            Some("e20"),
            EntryType::ERROR,
            json!({"error": "boom"}),
        ));
        let lines = replay_tail(&entries);
        assert_eq!(
            lines.last(),
            Some(&ReplayLine::Tool {
                ok: false,
                summary: "▸ write_file out".into(),
            })
        );
    }

    #[test]
    fn an_empty_log_yields_no_replay() {
        assert!(replay_tail(&[]).is_empty());
    }
}
