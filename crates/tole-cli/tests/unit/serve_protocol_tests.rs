use super::*;
use serde_json::json;

fn entry(seq: u64, text: &str) -> Entry {
    Entry {
        seq,
        id: format!("e_{seq}"),
        parent_id: None,
        kind: tole_core::entry::EntryType::new(tole_core::entry::EntryType::MESSAGE),
        timestamp: 0,
        payload: json!({"role": "user", "text": text}),
    }
}

fn log(n: u64) -> Vec<Entry> {
    (1..=n).map(|s| entry(s, "x")).collect()
}

#[test]
fn query_defaults_clamps_and_refuses_junk() {
    assert_eq!(
        parse_entries_query(None, None),
        Ok((0, ENTRIES_DEFAULT_LIMIT))
    );
    assert_eq!(parse_entries_query(Some("7"), Some("3")), Ok((7, 3)));
    assert_eq!(
        parse_entries_query(None, Some("999999")),
        Ok((0, ENTRIES_MAX_LIMIT))
    );
    for (a, l) in [
        (Some("-1"), None),
        (Some("x"), None),
        (None, Some("0")),
        (None, Some("-5")),
        (None, Some("many")),
    ] {
        assert!(
            matches!(parse_entries_query(a, l), Err(EntriesError::BadQuery(_))),
            "{a:?} {l:?}"
        );
    }
}

#[test]
fn pages_cover_the_log_exactly_once_in_order() {
    let all = log(10);
    let mut after = 0;
    let mut seen = Vec::new();
    loop {
        let p = page_of("s", &all, after, 4);
        seen.extend(p.entries.iter().map(|e| e.seq));
        assert_eq!(p.last_seq, 10);
        if !p.has_more {
            break;
        }
        assert!(p.next_after > after, "must make progress");
        after = p.next_after;
    }
    assert_eq!(seen, (1..=10).collect::<Vec<_>>());
}

#[test]
fn edges_empty_log_past_the_end_and_exact_fit() {
    let empty = page_of("s", &[], 0, 5);
    assert!(empty.entries.is_empty() && !empty.has_more);
    assert_eq!((empty.next_after, empty.last_seq), (0, 0));
    let all = log(3);
    let past = page_of("s", &all, 99, 5);
    assert!(past.entries.is_empty() && !past.has_more);
    assert_eq!(past.next_after, 99, "no progress: after is echoed back");
    let exact = page_of("s", &all, 0, 3);
    assert_eq!(exact.entries.len(), 3);
    assert!(!exact.has_more, "limit == remaining is not 'more'");
}

#[test]
fn seq_gaps_are_respected() {
    // seq is monotonic, not dense (registers and usage share the counter).
    let all = vec![entry(2, "a"), entry(5, "b"), entry(9, "c")];
    let p = page_of("s", &all, 2, 10);
    assert_eq!(p.entries.iter().map(|e| e.seq).collect::<Vec<_>>(), [5, 9]);
    assert_eq!(page_of("s", &all, 4, 1).next_after, 5);
}

#[test]
fn a_page_stops_at_the_byte_budget_but_always_makes_progress() {
    let big = "y".repeat(ENTRIES_BYTE_BUDGET / 2 + 10);
    let all = vec![entry(1, &big), entry(2, &big), entry(3, &big)];
    let p = page_of("s", &all, 0, 500);
    assert_eq!(p.entries.len(), 1, "second entry would pass the budget");
    assert!(p.has_more);
    // One entry larger than the whole budget is still delivered.
    let huge = vec![entry(1, &"z".repeat(ENTRIES_BYTE_BUDGET * 2))];
    let p = page_of("s", &huge, 0, 500);
    assert_eq!((p.entries.len(), p.has_more), (1, false));
}

#[test]
fn the_wire_shape_is_camel_case_and_entries_are_the_log_entries() {
    let p = page_of("s-1", &log(2), 0, 5);
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["id"], "s-1");
    assert_eq!(v["nextAfter"], 2);
    assert_eq!(v["hasMore"], false);
    assert_eq!(v["lastSeq"], 2);
    assert_eq!(v["entries"][0]["type"], "message");
    assert_eq!(v["entries"][0]["seq"], 1);
}

#[test]
fn a_file_read_matches_replay_and_skips_a_torn_tail() {
    use tole_core::entry::NewEntry;
    use tole_core::storage::{Commit, JsonlStorage};
    let dir = crate::test_dir::TestDir::new("tole-protocol");
    let mut s = JsonlStorage::create(&dir, "p1", None).unwrap();
    for t in ["one", "two", "three"] {
        let payload = json!({"role": "user", "text": t});
        let kind = tole_core::entry::EntryType::new(tole_core::entry::EntryType::MESSAGE);
        let new = match s.entries().last() {
            None => NewEntry::root(kind, payload),
            Some(prev) => NewEntry::with_parent(prev.id.clone(), kind, payload),
        };
        s.commit(Commit::new().entry(new)).unwrap();
    }
    let path = dir.join("p1.jsonl");
    // A writer mid-append: a newline-less fragment at the end.
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(b"[{\"kind\":\"entry\",\"seq\":99,\"id\":\"e_9")
            .unwrap();
    }
    let page = entries_page(&path, "p1", 0, 50).unwrap();
    let replayed: Vec<_> = s.entries().to_vec();
    assert_eq!(page.entries, replayed, "same entries as replay");
    assert!(!page.has_more);
    let tail = entries_page(&path, "p1", replayed[1].seq, 50).unwrap();
    assert_eq!(tail.entries, replayed[2..].to_vec());
    // A file that is gone (#915) is a defined `Missing`, not a raw read error.
    assert_eq!(
        entries_page(&dir.join("nope.jsonl"), "n", 0, 1).unwrap_err(),
        EntriesError::Missing
    );
    assert_eq!(
        entries_page(&dir.join("no-dir").join("n.jsonl"), "n", 0, 1).unwrap_err(),
        EntriesError::Missing
    );
    let _ = std::fs::remove_dir_all(&dir);
}
