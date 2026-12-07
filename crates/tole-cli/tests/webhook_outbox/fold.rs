//! Webhook outbox tests (fold).
#![allow(unused_imports)]
use super::support::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::collections::{btree_map, BTreeMap};
use std::time::Duration;
use tole_cli::webhook_out::outbox::*;
use tole_cli::webhook_out::KeySource;
use tole_cli::webhook_out::{event::MAX_BODY, Destination, Event};
use tole_core::web::AddrPolicy;

#[test]
fn a_line_round_trips_as_one_json_line() {
    for l in [
        enq("g", "cron:a:1", NOW),
        Line::Lease {
            dest: "g".into(),
            id: "x".into(),
            at: 1,
            lease_until: 2,
        },
        Line::Attempt {
            dest: "g".into(),
            id: "x".into(),
            n: 3,
            at: 1,
            outcome: "http_500".into(),
            next_at: 9,
        },
        Line::Done {
            dest: "g".into(),
            id: "x".into(),
            at: 1,
        },
        Line::Dead {
            dest: "g".into(),
            id: "x".into(),
            at: 1,
            code: EXPIRED.into(),
        },
    ] {
        let b = encode(&l).unwrap();
        assert_eq!(b.iter().filter(|&&c| c == b'\n').count(), 1);
        assert_eq!(*b.last().unwrap(), b'\n');
        let back: Line = serde_json::from_slice(&b[..b.len() - 1]).unwrap();
        assert_eq!(back, l);
    }
}

#[test]
fn a_stored_body_is_byte_identical() {
    let text = body("g", "cron:a:1", "cron_run_finished", NOW);
    let l = Line::enqueue("g", "cron:a:1", &text, NOW);
    let b = encode(&l).unwrap();
    let Line::Enqueue { body, .. } = serde_json::from_slice(&b[..b.len() - 1]).unwrap() else {
        panic!()
    };
    assert_eq!(body, text);
}

#[test]
fn a_line_over_the_cap_is_not_encoded() {
    let l = Line::enqueue("g", "i", &"x".repeat(MAX_LINE), NOW);
    assert_eq!(encode(&l), Err(EncodeError::TooLong));
}

#[test]
fn a_writer_ends_a_torn_tail_before_appending() {
    assert_eq!(separator(None), b"");
    assert_eq!(separator(Some(b'\n')), b"");
    assert_eq!(separator(Some(b'}')), b"\n");
}

#[test]
fn the_fold_follows_one_event_to_done() {
    let mut bytes = file(&[enq("g", "a", NOW)]);
    let f = folded(&bytes, NOW);
    assert!(f.has("g", "a"));
    assert_eq!(f.pending_count("g"), 1);
    assert_eq!(f.get("g", "a").unwrap().offset, 0);

    bytes.extend(file(&[
        Line::Attempt {
            dest: "g".into(),
            id: "a".into(),
            n: 1,
            at: NOW,
            outcome: "http_500".into(),
            next_at: NOW + 2,
        },
        Line::Done {
            dest: "g".into(),
            id: "a".into(),
            at: NOW + 3,
        },
    ]));
    let f = folded(&bytes, NOW + 3);
    let e = f.get("g", "a").unwrap();
    assert_eq!(e.attempts, 1);
    assert_eq!(e.terminal, Some(Terminal::Done));
    assert_eq!(f.pending_count("g"), 0);
}

#[test]
fn lines_are_keyed_by_destination_and_id() {
    let bytes = file(&[
        enq("one", "same-id", NOW),
        enq("two", "same-id", NOW),
        Line::Done {
            dest: "one".into(),
            id: "same-id".into(),
            at: NOW,
        },
    ]);
    let f = folded(&bytes, NOW);
    assert_eq!(f.pending_count("one"), 0);
    assert_eq!(
        f.pending_count("two"),
        1,
        "the other destination is untouched"
    );
}

#[test]
fn a_torn_tail_is_not_consumed_until_it_is_complete() {
    let a = file(&[enq("g", "a", NOW)]);
    let b = file(&[enq("g", "b", NOW)]);
    let mut bytes = a.clone();
    bytes.extend(&b[..b.len() - 5]); // the second line is torn
    let mut f = Fold::default();
    let n = f.feed(&bytes, 0, opts(NOW));
    assert_eq!(n, a.len());
    assert!(f.has("g", "a") && !f.has("g", "b"));
    assert_eq!(f.bad_lines, 0, "a torn tail is not a bad line yet");

    // The writer completes it; resuming from the consumed offset sees it whole.
    let mut rest = bytes[n..].to_vec();
    rest.extend(&b[b.len() - 5..]);
    let n2 = f.feed(&rest, n, opts(NOW));
    assert_eq!(n2, rest.len());
    assert!(f.has("g", "b"));
    assert_eq!(f.get("g", "b").unwrap().offset, a.len());
}

#[test]
fn a_fragment_that_a_later_writer_terminated_is_one_bad_line() {
    let a = file(&[enq("g", "a", NOW)]);
    let torn = &file(&[enq("g", "b", NOW)])[..20];
    let mut bytes = a;
    bytes.extend(torn);
    bytes.extend(separator(Some(*torn.last().unwrap())));
    bytes.extend(file(&[enq("g", "c", NOW)]));
    let f = folded(&bytes, NOW);
    assert_eq!(f.bad_lines, 1);
    assert!(f.has("g", "a") && f.has("g", "c") && !f.has("g", "b"));
}

#[test]
fn garbage_and_overlong_lines_are_skipped_and_counted() {
    let mut bytes = b"not json\n\n{\"k\":\"nope\"}\n".to_vec();
    bytes.extend(vec![b'x'; MAX_LINE + 1]);
    bytes.push(b'\n');
    bytes.extend(file(&[enq("g", "a", NOW)]));
    let f = folded(&bytes, NOW);
    assert_eq!(f.bad_lines, 3, "the empty line is not counted");
    assert!(f.has("g", "a"));
}

#[test]
fn a_line_with_no_enqueue_is_ignored() {
    let bytes = file(&[
        Line::Done {
            dest: "g".into(),
            id: "ghost".into(),
            at: NOW,
        },
        Line::Lease {
            dest: "g".into(),
            id: "ghost".into(),
            at: NOW,
            lease_until: NOW + 5,
        },
        Line::Attempt {
            dest: "g".into(),
            id: "ghost".into(),
            n: 1,
            at: NOW,
            outcome: "x".into(),
            next_at: 0,
        },
        Line::Dead {
            dest: "g".into(),
            id: "ghost".into(),
            at: NOW,
            code: "x".into(),
        },
    ]);
    let f = folded(&bytes, NOW);
    assert_eq!(f.ignored, 4);
    assert!(!f.has("g", "ghost"));
}

#[test]
fn the_first_enqueue_wins_and_a_terminal_line_is_final() {
    let bytes = file(&[
        enq("g", "a", NOW),
        Line::enqueue("g", "a", "a different body", NOW + 99),
        Line::Done {
            dest: "g".into(),
            id: "a".into(),
            at: NOW,
        },
        Line::Dead {
            dest: "g".into(),
            id: "a".into(),
            at: NOW,
            code: "x".into(),
        },
    ]);
    let f = folded(&bytes, NOW);
    assert_eq!(f.get("g", "a").unwrap().at, NOW);
    assert_eq!(f.get("g", "a").unwrap().terminal, Some(Terminal::Done));
    assert_eq!(f.ignored, 2);
}

#[test]
fn a_far_future_lease_is_ignored() {
    let lease = |until| Line::Lease {
        dest: "g".into(),
        id: "a".into(),
        at: NOW,
        lease_until: until,
    };
    let f = folded(&file(&[enq("g", "a", NOW), lease(NOW + 15)]), NOW);
    assert_eq!(f.get("g", "a").unwrap().lease_until, NOW + 15);
    let f = folded(&file(&[enq("g", "a", NOW), lease(NOW + 10_000_000)]), NOW);
    assert_eq!(f.get("g", "a").unwrap().lease_until, 0);
    assert_eq!(f.ignored, 1);
    assert_eq!(f.due(NOW).len(), 1, "the forged lease does not park it");
}
