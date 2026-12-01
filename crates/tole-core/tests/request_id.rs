//! #1355: the client's request id rides on the user message of a turn, and
//! the transcript can say what a repeat of it means: the turn it opened, its
//! final answer once it has one, and whether a prompt is the text that was sent.

#[path = "support/test_dir.rs"]
mod test_dir;
use serde_json::json;
use test_dir::TestDir;
use tole_core::cancel::CancelToken;
use tole_core::mock::MockProvider;
use tole_core::provider::ProviderOutput;
use tole_core::storage::{JsonlStorage, Storage};
use tole_core::tool::ToolRegistry;
use tole_core::turn::transcript::{submitted, REQUEST_ID};
use tole_core::turn::{run_turn, run_user_turn, TurnOutcome, UserTurn};

fn session(dir: &TestDir) -> JsonlStorage {
    std::fs::create_dir_all(dir.join("sess")).unwrap();
    JsonlStorage::create(dir.join("sess"), "s", None).unwrap()
}

fn say(
    s: &mut JsonlStorage,
    text: &str,
    request_id: Option<&str>,
    cancel: &CancelToken,
    answer: &str,
) -> TurnOutcome {
    let mut p = MockProvider::scripted(vec![ProviderOutput::Final {
        text: answer.into(),
    }]);
    let input = UserTurn {
        text,
        images: &[],
        request_id,
    };
    run_user_turn(s, &mut p, &ToolRegistry::default(), &input, cancel, None).unwrap()
}

#[test]
fn the_id_is_recorded_on_the_user_message_and_found_again_after_a_reopen() {
    let dir = TestDir::new("tole-reqid");
    let mut s = session(&dir);
    let out = say(
        &mut s,
        "hello",
        Some("r-1"),
        &CancelToken::default(),
        "hi there",
    );
    assert!(matches!(out, TurnOutcome::Final { .. }), "{out:?}");

    let user = s
        .entries()
        .iter()
        .find(|e| e.payload["role"] == "user")
        .unwrap();
    assert_eq!(user.payload[REQUEST_ID], json!("r-1"));
    assert_eq!(user.payload["text"], json!("hello"));

    // A reopened log (a restart) says the same: the id lives in the file.
    drop(s);
    let log = JsonlStorage::open_read_only(dir.join("sess/s.jsonl")).unwrap();
    let found = submitted(log.entries(), "r-1").expect("the id is in the log");
    assert_eq!(found.entry.payload["text"], json!("hello"));
    assert_eq!(found.answer, Some("hi there"));
    assert!(found.is_prompt("hello") && !found.is_prompt("hell") && !found.is_prompt("hello!"));
    assert!(submitted(log.entries(), "r-2").is_none());
}

#[test]
fn a_turn_without_an_id_records_none_and_matches_nothing() {
    let dir = TestDir::new("tole-reqid-none");
    let mut s = session(&dir);
    let mut p = MockProvider::scripted(vec![ProviderOutput::Final { text: "ok".into() }]);
    run_turn(&mut s, &mut p, &ToolRegistry::default(), "plain").unwrap();
    let user = s
        .entries()
        .iter()
        .find(|e| e.payload["role"] == "user")
        .unwrap();
    assert!(user.payload.get(REQUEST_ID).is_none(), "{}", user.payload);
    assert!(submitted(s.entries(), "").is_none());
}

#[test]
fn an_id_finds_its_own_turn_among_several() {
    let dir = TestDir::new("tole-reqid-many");
    let mut s = session(&dir);
    let go = CancelToken::default();
    say(&mut s, "one", Some("a"), &go, "first answer");
    say(&mut s, "two", None, &go, "second answer");
    say(&mut s, "three", Some("c"), &go, "third answer");
    assert_eq!(
        submitted(s.entries(), "a").unwrap().answer,
        Some("first answer")
    );
    assert_eq!(
        submitted(s.entries(), "c").unwrap().answer,
        Some("third answer")
    );
}

#[test]
fn a_turn_that_ended_without_an_answer_has_none() {
    let dir = TestDir::new("tole-reqid-cancel");
    let mut s = session(&dir);
    let cancelled = CancelToken::default();
    cancelled.cancel();
    let out = say(&mut s, "never mind", Some("r-c"), &cancelled, "unused");
    assert!(matches!(out, TurnOutcome::Cancelled), "{out:?}");
    let found = submitted(s.entries(), "r-c").expect("the user message is durable");
    assert_eq!(found.answer, None);
}

#[cfg(feature = "shell-tools")]
#[test]
fn the_recall_block_of_a_first_prompt_is_not_a_different_text() {
    use tole_core::memory::{format_recall_block, MemoryConfig, RecallHit};
    use tole_core::turn::transcript::RECALL_BLOCK_START;
    // The marker the transcript strips is the one the memory loop writes.
    let cfg = MemoryConfig {
        bin: "uteke".into(),
        room: "repo-x".into(),
        limit: 3,
    };
    let hit = RecallHit {
        score: 0.5,
        content: "something".into(),
    };
    let block = format_recall_block(&cfg, &[hit]);
    assert!(block.starts_with(RECALL_BLOCK_START), "{block:?}");

    let dir = TestDir::new("tole-reqid-recall");
    let mut s = session(&dir);
    let recorded = format!("what now{block}");
    say(
        &mut s,
        &recorded,
        Some("r-m"),
        &CancelToken::default(),
        "ok",
    );
    let found = submitted(s.entries(), "r-m").unwrap();
    assert!(found.is_prompt("what now"), "the client's own words");
    assert!(found.is_prompt(&recorded));
    assert!(
        !found.is_prompt("what"),
        "a prefix that is not the recall block"
    );
}

#[test]
fn a_notice_or_compaction_after_the_answer_does_not_make_the_turn_unanswered() {
    use tole_core::entry::{EntryType, NewEntry};
    use tole_core::storage::Commit;
    let dir = TestDir::new("tole-reqid-trailing");
    let mut s = session(&dir);
    say(
        &mut s,
        "hello",
        Some("r-1"),
        &CancelToken::default(),
        "hi there",
    );
    // What a host appends around a settled turn: a session notice (an MCP server
    // that did not start) and, later, a compaction entry.
    s.commit(Commit::new().entry(NewEntry::root(
        EntryType::new(EntryType::ERROR),
        json!({"notice": "mcp_server_not_started", "server": "x", "error": "boom"}),
    )))
    .unwrap();
    s.commit(Commit::new().entry(NewEntry::root(
        EntryType::new("compaction"),
        json!({"summary": "s"}),
    )))
    .unwrap();
    let found = submitted(s.entries(), "r-1").unwrap();
    assert_eq!(found.answer, Some("hi there"));
}
