//! Audit of the compaction view invariants (#1360).
//!
//! omp 19.4.0 fixed four compaction defects: turns the model could still see
//! were dropped after a reset, tool results were counted twice when sizing a
//! request, remote compaction broke on reused history with images, and token
//! counters outlived the session. tole's compaction is a client-side summary
//! sized from provider-reported usage, so most of that cannot happen here; these
//! tests pin the parts that can, next to `turn_compaction.rs`.
//!
//! | omp defect | tole | where |
//! |---|---|---|
//! | turns dropped after a reset (`/clear`) | `/new` starts a new session, nothing carries over; the only way to carry a compacted history is a fork, tested here | `a_fork_*` |
//! | tool results counted twice when sizing | the trigger reads the provider's reported prompt tokens, or the durable context-overflow flag (`overflow_pending`); neither sizes the entries (they read them only for structure: where a turn starts) | `the_trigger_*` |
//! | remote compaction with reused history and images | no remote compaction; images ride along verbatim in the summary input and the kept tail | `images_*` |
//! | counters that outlive the session | compaction and usage state is derived from the ledger by functions that take `&dyn Storage`, so there is no token counter beside it (a live session caches only the model's context window); a reopened ledger gives the same answers | `compaction_state_*` |

use serde_json::json;
use serde_json::Value;
use tole_core::entry::Entry;
use tole_core::entry::EntryType;
use tole_core::entry::NewEntry;
use tole_core::image::ImageRef;
use tole_core::provider::Provider;
use tole_core::provider::ProviderError;
use tole_core::provider::ProviderOutput;
use tole_core::storage::Commit;
use tole_core::storage::JsonlStorage;
use tole_core::storage::Storage;
use tole_core::storage::UsageRecord;
use tole_core::turn::compaction::{compact, due, last_prompt_tokens, view, Policy, KIND};

fn storage() -> (JsonlStorage, crate::test_dir::TestDir) {
    let d = crate::test_dir::TestDir::new("tole-compaction-audit");
    (JsonlStorage::create(&d, "s", None).unwrap(), d)
}

fn msg(role: &str, text: &str) -> NewEntry {
    NewEntry::root(
        EntryType::new(EntryType::MESSAGE),
        json!({"role": role, "text": text}),
    )
}

fn usage_row(s: &mut JsonlStorage, entry_id: &str, prompt_tokens: u64) {
    s.commit(Commit::new().usage(UsageRecord {
        id: String::new(),
        entry_id: entry_id.to_string(),
        usage: json!({"prompt_tokens": prompt_tokens, "completion_tokens": 10}),
        cost_usd: None,
    }))
    .unwrap();
}

/// One settled turn whose answer reports `prompt_tokens`.
fn turn(s: &mut JsonlStorage, user: &str, answer: &str, prompt_tokens: u64) {
    s.commit(Commit::new().entry(msg("user", user))).unwrap();
    let out = s
        .commit(Commit::new().entry(msg("assistant", answer)))
        .unwrap();
    usage_row(s, &out[0].id, prompt_tokens);
}

/// Answers the summary call with a fixed text and records what it was sent.
struct Summarizer {
    seen: Vec<Vec<Entry>>,
}

impl Provider for Summarizer {
    fn complete(&mut self, t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        self.seen.push(t.to_vec());
        Ok(ProviderOutput::Final {
            text: "SUMMARY".into(),
        })
    }
    fn last_usage(&self) -> Option<Value> {
        Some(json!({"prompt_tokens": 9_000, "completion_tokens": 200}))
    }
}

fn summarizer() -> Summarizer {
    Summarizer { seen: Vec::new() }
}

fn texts(t: &[Entry]) -> Vec<String> {
    t.iter()
        .map(|e| e.payload["text"].as_str().unwrap_or("").to_string())
        .collect()
}

/// u1 a1 u2 a2 u3 a3, compacted (summary stands for u1..a2, kept tail u3 a3),
/// then one more turn u4 a4.
fn compacted_session() -> (JsonlStorage, crate::test_dir::TestDir) {
    let (mut s, d) = storage();
    turn(&mut s, "u1", "a1", 1_000);
    turn(&mut s, "u2", "a2", 2_000);
    turn(&mut s, "u3", "a3", 3_000);
    let done = compact(&mut s, &mut summarizer(), 1).unwrap();
    assert!(done.is_some(), "the fixture must compact");
    turn(&mut s, "u4", "a4", 500);
    (s, d)
}

#[test]
fn a_fork_after_a_compaction_sees_what_the_source_sees() {
    let (s, d) = compacted_session();
    let want = texts(&view(s.entries()));
    assert_eq!(want.len(), 5, "summary, u3, a3, u4, a4: {want:?}");
    let f = JsonlStorage::fork(d.join("s.jsonl"), &d, "f", None).unwrap();
    assert!(f.entries().iter().any(|e| e.kind.as_str() == KIND));
    assert_eq!(texts(&view(f.entries())), want);
}

#[test]
fn a_fork_carries_no_usage_so_it_never_triggers_a_compaction_by_itself() {
    // A fork copies entries, not usage rows (`JsonlStorage::fork`): the size of
    // its last prompt is unknown until its first call reports usage, so `due`
    // must say "not yet" rather than act on a number that is not its own.
    let (s, d) = compacted_session();
    assert!(!s.usages().is_empty());
    let f = JsonlStorage::fork(d.join("s.jsonl"), &d, "f", None).unwrap();
    assert!(f.usages().is_empty());
    assert_eq!(last_prompt_tokens(&f), None);
    // Positive control: the source, with its usage rows, IS due at this policy,
    // so "not due" on the fork comes from the missing usage and nothing else.
    assert!(due(&Policy::new(100), &s));
    assert!(!due(&Policy::new(100), &f));
}

#[test]
fn a_fork_before_a_compaction_has_the_full_transcript_and_no_compaction() {
    let (s, d) = compacted_session();
    let a2 = s
        .entries()
        .iter()
        .find(|e| e.payload["text"] == json!("a2"))
        .unwrap()
        .id
        .clone();
    let f = JsonlStorage::fork(d.join("s.jsonl"), &d, "f", Some(&a2)).unwrap();
    assert!(f.entries().iter().all(|e| e.kind.as_str() != KIND));
    let v = view(f.entries());
    assert!(
        matches!(v, std::borrow::Cow::Borrowed(_)),
        "nothing to fold"
    );
    assert_eq!(texts(&v), ["u1", "a1", "u2", "a2"]);
}

fn msg_with_images(role: &str, text: &str, images: Value) -> NewEntry {
    NewEntry::root(
        EntryType::new(EntryType::MESSAGE),
        json!({"role": role, "text": text, "images": images}),
    )
}

#[test]
fn images_ride_along_in_the_summary_input_and_the_kept_tail() {
    let (mut s, _d) = storage();
    // Real image references (the shape `ImageRef::from_value` accepts).
    let image = |name: &str| ImageRef {
        path: format!("/tmp/{name}.png"),
        mime: "image/png".into(),
        bytes: 3,
        fnv1a64: "0000000000000000".into(),
    };
    let (old_ref, tail_ref) = (image("img-old"), image("img-tail"));
    let old = json!([old_ref.to_value()]);
    let tail = json!([tail_ref.to_value()]);
    s.commit(Commit::new().entry(msg_with_images("user", "u1", old.clone())))
        .unwrap();
    let a1 = s
        .commit(Commit::new().entry(msg("assistant", "a1")))
        .unwrap();
    usage_row(&mut s, &a1[0].id, 1_000);
    s.commit(Commit::new().entry(msg_with_images("user", "u2", tail.clone())))
        .unwrap();
    let a2 = s
        .commit(Commit::new().entry(msg("assistant", "a2")))
        .unwrap();
    usage_row(&mut s, &a2[0].id, 2_000);

    let mut p = summarizer();
    assert!(compact(&mut s, &mut p, 1).unwrap().is_some());

    // The summary call is sent the old turn as it is, image reference included.
    let sent = &p.seen[0];
    assert_eq!(
        sent.iter()
            .find(|e| e.payload["text"] == json!("u1"))
            .unwrap()
            .payload["images"],
        old
    );
    // The kept tail keeps its image; the synthetic summary message has none.
    let v = view(s.entries());
    let kept = v.iter().find(|e| e.payload["text"] == json!("u2")).unwrap();
    assert_eq!(kept.payload["images"], tail);
    assert_eq!(
        ImageRef::from_value(&kept.payload["images"][0]),
        Some(tail_ref),
        "the kept image reference still parses as an ImageRef"
    );
    assert!(v[0].payload.get("images").is_none());
    assert!(
        v.iter().all(|e| e.payload["text"] != json!("u1")),
        "old turn is folded away"
    );
}

#[test]
fn the_trigger_follows_provider_usage_not_the_size_of_the_entries() {
    let (mut s, _d) = storage();
    let policy = Policy::new(1_000); // threshold 800 at the default 0.8
    turn(&mut s, "u1", "a1", 10);
    turn(&mut s, "u2", "a2", 10);
    assert!(!due(&policy, &s));

    // A huge tool result with no usage row of its own changes nothing: the
    // trigger never re-counts entries, so a result cannot be counted twice.
    s.commit(Commit::new().entry(NewEntry::root(
        EntryType::new(EntryType::TOOL_RESULT),
        json!({"ok": true, "output": "x".repeat(400_000)}),
    )))
    .unwrap();
    assert_eq!(last_prompt_tokens(&s), Some(10));
    assert!(!due(&policy, &s));

    // Only a reported prompt size at the threshold makes it due.
    turn(&mut s, "u3", "a3", 900);
    assert_eq!(last_prompt_tokens(&s), Some(900));
    assert!(due(&policy, &s));
}

#[test]
fn compaction_state_survives_a_reopen_of_the_ledger() {
    // A fresh read of the same ledger answers the same as the live storage
    // (what an evicted live session sees when it is opened again). This catches
    // drift between the in-memory replay and the file; that no counter lives
    // beside the ledger is structural: the functions under test take
    // `&dyn Storage` and nothing else.
    let (s, d) = compacted_session();
    let reopened = JsonlStorage::open_read_only(d.join("s.jsonl")).unwrap();
    assert_eq!(last_prompt_tokens(&reopened), last_prompt_tokens(&s));
    assert_eq!(texts(&view(reopened.entries())), texts(&view(s.entries())));
    for policy in [Policy::new(100), Policy::new(1_000_000)] {
        assert_eq!(due(&policy, &reopened), due(&policy, &s));
    }
}
