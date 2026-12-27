use super::*;
use crate::entry::{EntryType, NewEntry};
use serde_json::json;
use std::fs::OpenOptions;

fn uniq_dir(tag: &str) -> crate::test_dir::TestDir {
    crate::test_dir::TestDir::new(&format!("tole-{tag}"))
}

fn msg(v: Value) -> NewEntry {
    NewEntry::root(EntryType::new(EntryType::MESSAGE), v)
}

/// Inject a REAL mid-write failure (ENOSPC) by re-pointing the
/// writer at /dev/full, then drive the poison contract end-to-end:
/// the failing commit errors, every later commit hits the poison
/// gate, in-memory state stays untouched, and a re-open discards
/// the fragment and works again. Direct field access is the honest
/// injection point here — chmod-based injection is ineffective
/// because create() already holds a write-enabled fd (cora ronde-2
/// caught the chmod variant as a false-coverage MAJOR).
/// Issue #248 regression: the storage boundary itself refuses ids
/// that could escape the sessions dir — no caller can skip the
/// validation by forgetting it upstream.
#[test]
fn create_named_refuses_unsafe_session_ids() {
    let dir = uniq_dir("sid");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for bad in [
        "../../evil",
        "/abs/path",
        "a/b",
        "a\\b",
        "..",
        "",
        "a b",
        "id;rm",
    ] {
        assert!(
            JsonlStorage::create_named(&dir, bad, None, None, None).is_err(),
            "must refuse: {bad:?}"
        );
    }
    // The safe charset still works.
    assert!(JsonlStorage::create_named(&dir, "s-abc123", None, None, None).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Issue #295: one shared rule — uppercase and `_` are valid,
/// traversal and over-long ids are not.
#[test]
fn is_valid_session_id_table() {
    let max = "a".repeat(64);
    for ok in ["s-abc123", "ABC", "a_b", "Mixed_Case-1", max.as_str()] {
        assert!(is_valid_session_id(ok), "must accept: {ok:?}");
    }
    let long = "a".repeat(65);
    for bad in ["", "..", "../x", "a/b", "a\\b", "a.b", "a b", long.as_str()] {
        assert!(!is_valid_session_id(bad), "must reject: {bad:?}");
    }
}

#[test]
fn failed_append_poisons_until_reopen() {
    let dir = uniq_dir("poison");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = JsonlStorage::create(&dir, "p", None).unwrap();
    s.commit(Commit::new().entry(msg(json!({ "n": 1 }))))
        .unwrap();

    // Swap the writer to /dev/full: every write() returns ENOSPC.
    // Linux-only inside the test body (the unix gate covers macOS/
    // FreeBSD where /dev/full does not exist) — skip honestly there
    // instead of panicking (CodeCora CI annotation).
    match OpenOptions::new().write(true).open("/dev/full") {
        Ok(f) => {
            s.writer = BufWriter::new(f);
            s.good_len = 0; // /dev/full is empty: keep the stale-handle check quiet
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("/dev/full unavailable on this platform — poison path untested here");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        Err(e) => panic!("unexpected error opening /dev/full: {e}"),
    }

    let first = s.commit(Commit::new().entry(msg(json!({ "n": 2 }))));
    assert!(first.is_err(), "append to /dev/full must fail");

    // Poisoned: the retry (the exact bug #53 describes) is refused.
    let second = s
        .commit(Commit::new().entry(msg(json!({ "n": 3 }))))
        .unwrap_err();
    assert!(
        second.to_string().contains("poisoned"),
        "second commit must hit the poison gate, got: {second}"
    );
    // In-memory state was never mutated by the failed commits.
    assert_eq!(s.entries().len(), 1);
    assert_eq!(s.last_seq(), 1);

    // compact() is the sanctioned recovery (CodeCora round-2): it
    // atomically rewrites the file from complete records only, so
    // the poison clears and commits work again WITHOUT a reopen.
    // The snapshot carries seq = 2 (header + snapshot line); the
    // post-compact commit continues from there as seq 3.
    s.compact().unwrap();
    s.commit(Commit::new().entry(msg(json!({ "n": 2 }))))
        .unwrap();
    assert_eq!(s.entries().len(), 2);
    assert_eq!(s.last_seq(), 3);

    // Recovery: reopen the REAL file — replay now includes the
    // compact snapshot AND the post-compact commit; the session is
    // fully usable again.
    drop(s);
    let path = dir.join("p.jsonl");
    let mut reopened = JsonlStorage::open(&path).unwrap();
    assert_eq!(reopened.entries().len(), 2);
    reopened
        .commit(Commit::new().entry(msg(json!({ "n": 3 }))))
        .unwrap();
    assert_eq!(reopened.last_seq(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

/// O(new) commit validation (#52): intra-commit parents resolve via
/// the local new-id set, duplicates across commits still rejected.
#[test]
fn intra_commit_parents_and_duplicate_ids_still_validated() {
    let dir = uniq_dir("p_ids");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = JsonlStorage::create(&dir, "ids", None).unwrap();
    // parent references an earlier entry IN THE SAME commit.
    let c = Commit::new()
        .entry(msg(json!({ "role": "parent" })))
        .entry(NewEntry::with_parent(
            "e_1",
            EntryType::new(EntryType::MESSAGE),
            json!({ "role": "child" }),
        ));
    s.commit(c).unwrap();
    assert_eq!(s.entries().len(), 2);
    // Duplicate id across commits is still refused.
    let dup = NewEntry {
        id: Some("e_1".into()),
        parent_id: None,
        kind: EntryType::new(EntryType::MESSAGE),
        payload: json!({}),
        timestamp: 0,
    };
    assert!(s
        .commit(Commit::new().entry(dup))
        .unwrap_err()
        .to_string()
        .contains("duplicate"));
    let _ = std::fs::remove_dir_all(&dir);
}
