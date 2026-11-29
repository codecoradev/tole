//! Webhook outbox tests (lease).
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
fn due_gives_one_event_per_destination_oldest_first() {
    let bytes = file(&[
        enq("one", "a", NOW),
        enq("one", "b", NOW),
        enq("two", "c", NOW),
    ]);
    let f = folded(&bytes, NOW);
    let due = f.due(NOW);
    assert_eq!(due.len(), 2);
    assert_eq!((due[0].0, due[0].1), ("one", "a"));
    assert_eq!((due[1].0, due[1].1), ("two", "c"));
}

#[test]
fn due_skips_leased_waiting_finished_and_expired_events() {
    let bytes = file(&[
        enq("g", "leased", NOW),
        Line::Lease {
            dest: "g".into(),
            id: "leased".into(),
            at: NOW,
            lease_until: NOW + 15,
        },
    ]);
    let f = folded(&bytes, NOW);
    assert!(f.due(NOW).is_empty(), "leased");
    assert_eq!(f.due(NOW + 16).len(), 1, "the lease ran out");

    let waiting = file(&[
        enq("g", "w", NOW),
        Line::Attempt {
            dest: "g".into(),
            id: "w".into(),
            n: 1,
            at: NOW,
            outcome: "timeout".into(),
            next_at: NOW + 30,
        },
    ]);
    let f = folded(&waiting, NOW);
    assert!(f.due(NOW + 10).is_empty(), "waiting for its retry time");
    assert_eq!(f.due(NOW + 30).len(), 1);

    let f = folded(&file(&[enq("g", "e", NOW)]), NOW);
    let late = NOW + CRON_DEADLINE_SECS;
    assert!(f.due(late).is_empty(), "past its deadline");
    assert_eq!(f.expired(late), vec![("g", "e")]);
    assert!(f.expired(NOW).is_empty());
}

#[test]
fn a_result_ends_the_lease_and_counts_the_attempt() {
    let bytes = file(&[
        enq("g", "a", NOW),
        Line::Lease {
            dest: "g".into(),
            id: "a".into(),
            at: NOW,
            lease_until: NOW + 15,
        },
        Line::Attempt {
            dest: "g".into(),
            id: "a".into(),
            n: 1,
            at: NOW + 1,
            outcome: "http_503".into(),
            next_at: NOW + 3,
        },
    ]);
    let f = folded(&bytes, NOW + 1);
    let e = f.get("g", "a").unwrap();
    assert_eq!((e.attempts, e.lease_until, e.next_at), (1, 0, NOW + 3));
}

#[test]
fn the_queue_is_bounded_per_destination() {
    let mut f = Fold::default();
    let mut bytes = Vec::new();
    for i in 0..MAX_PENDING_PER_DESTINATION {
        bytes.extend(file(&[Line::Enqueue {
            dest: "g".into(),
            id: format!("e{i}"),
            at: NOW,
            deadline: NOW + 1,
            body: String::new(),
        }]));
    }
    f.feed(&bytes, 0, opts(NOW));
    assert!(f.queue_full("g"));
    assert!(!f.queue_full("other"));
}

#[test]
fn a_well_formed_event_validates() {
    let d = dest(&[Event::CronRunFinished]);
    let b = body("g", "cron:a:1", "cron_run_finished", NOW);
    assert_eq!(validate("g", "cron:a:1", &b, Some(&d), NOW), Ok(()));
}

#[test]
fn validation_refuses_what_the_destination_does_not_allow() {
    let d = dest(&[Event::CronRunFinished]);
    let ok = body("g", "i", "cron_run_finished", NOW);
    // A destination that is not (or no longer) configured.
    assert_eq!(validate("g", "i", &ok, None, NOW), Err(BAD_LINE));
    // The body names another destination.
    let other = body("other", "i", "cron_run_finished", NOW);
    assert_eq!(validate("g", "i", &other, Some(&d), NOW), Err(BAD_LINE));
    // A type the destination does not list, or an unknown one.
    let approval = body("g", "i", "approval_requested", NOW);
    assert_eq!(validate("g", "i", &approval, Some(&d), NOW), Err(BAD_LINE));
    let unknown = body("g", "i", "rm_rf", NOW);
    assert_eq!(validate("g", "i", &unknown, Some(&d), NOW), Err(BAD_LINE));
    // The body carries another id than the line.
    assert_eq!(validate("g", "j", &ok, Some(&d), NOW), Err(BAD_LINE));
}

#[test]
fn validation_refuses_a_bad_body_or_id() {
    let d = dest(&[Event::CronRunFinished]);
    assert_eq!(validate("g", "i", "not json", Some(&d), NOW), Err(BAD_LINE));
    assert_eq!(validate("g", "i", "[]", Some(&d), NOW), Err(BAD_LINE));
    let v2 = body("g", "i", "cron_run_finished", NOW).replace(r#""v":1"#, r#""v":2"#);
    assert_eq!(validate("g", "i", &v2, Some(&d), NOW), Err(BAD_LINE));
    // An id outside the delivery charset, even when the body agrees.
    let bad = body("g", "a b", "cron_run_finished", NOW);
    assert_eq!(validate("g", "a b", &bad, Some(&d), NOW), Err(BAD_LINE));
    // A body over the cap.
    let big = format!(
        r#"{{"v":1,"id":"i","type":"cron_run_finished","destination":"g","at":{NOW},"data":"{}"}}"#,
        "x".repeat(MAX_BODY)
    );
    assert_eq!(validate("g", "i", &big, Some(&d), NOW), Err(BAD_LINE));
}

#[test]
fn validation_bounds_the_age_of_an_event() {
    let d = dest(&[Event::CronRunFinished]);
    let at = |t| body("g", "i", "cron_run_finished", t);
    assert_eq!(
        validate("g", "i", &at(NOW + SKEW_SECS), Some(&d), NOW),
        Ok(())
    );
    assert_eq!(
        validate("g", "i", &at(NOW + SKEW_SECS + 1), Some(&d), NOW),
        Err(BAD_LINE),
        "from the future"
    );
    let now = NOW + CRON_DEADLINE_SECS;
    assert_eq!(validate("g", "i", &at(NOW), Some(&d), now), Ok(()));
    assert_eq!(
        validate("g", "i", &at(NOW), Some(&d), now + 1),
        Err(EXPIRED)
    );
}

#[test]
fn a_built_event_passes_validation() {
    // The producer (event.rs) and the sender's check agree.
    use tole_cli::webhook_out::event::{cron_run_finished, CronRun};
    use tole_core::ledger::RunStatus;
    let run = CronRun {
        job_id: "daily",
        job_name: None,
        fire_id: "daily@1/2.3",
        status: RunStatus::Ok,
        scheduled_for: NOW,
        finished_at: NOW,
        output: "hi",
        session_id: None,
    };
    let built = cron_run_finished("g", NOW, &run, &|s| s.to_string()).unwrap();
    let text = String::from_utf8(built.body).unwrap();
    let d = dest(&[Event::CronRunFinished]);
    assert_eq!(validate("g", &built.id, &text, Some(&d), NOW), Ok(()));
    // And it fits on one outbox line.
    assert!(encode(&Line::enqueue("g", &built.id, &text, NOW)).is_ok());
}

#[test]
fn a_crafted_timestamp_cannot_overflow_the_checks() {
    let d = dest(&[Event::CronRunFinished]);
    let at = |t: i64| body("g", "i", "cron_run_finished", t);
    // i64::MIN reads as absurdly old, i64::MAX as from the future: refused,
    // never a panic and never a wrap that passes the age check.
    assert_eq!(
        validate("g", "i", &at(i64::MIN), Some(&d), NOW),
        Err(EXPIRED)
    );
    assert_eq!(
        validate("g", "i", &at(i64::MAX), Some(&d), NOW),
        Err(BAD_LINE)
    );
    // The same holds when the caller's own clock is extreme.
    assert_eq!(
        validate("g", "i", &at(i64::MIN), Some(&d), i64::MAX),
        Err(EXPIRED)
    );
    assert_eq!(
        validate("g", "i", &at(i64::MAX), Some(&d), i64::MIN),
        Err(BAD_LINE)
    );
}

#[test]
fn a_crafted_lease_or_deadline_cannot_overflow_the_fold() {
    let bytes = file(&[
        Line::Enqueue {
            dest: "g".into(),
            id: "a".into(),
            at: i64::MIN,
            deadline: i64::MAX,
            body: String::new(),
        },
        Line::Lease {
            dest: "g".into(),
            id: "a".into(),
            at: i64::MIN,
            lease_until: i64::MAX,
        },
    ]);
    let mut f = Fold::default();
    f.feed(
        &bytes,
        0,
        FoldOptions {
            now: i64::MAX,
            max_lease_ahead: i64::MAX,
        },
    );
    assert!(f.has("g", "a"));
    let _ = f.due(i64::MAX);
    let _ = f.expired(i64::MIN);
    assert_eq!(
        Line::enqueue("g", "x", "", i64::MAX).clone(),
        Line::Enqueue {
            dest: "g".into(),
            id: "x".into(),
            at: i64::MAX,
            deadline: i64::MAX,
            body: String::new(),
        }
    );
}

#[test]
fn a_far_future_next_attempt_does_not_park_an_event() {
    let bytes = file(&[
        enq("g", "a", NOW),
        Line::Attempt {
            dest: "g".into(),
            id: "a".into(),
            n: 1,
            at: NOW,
            outcome: "x".into(),
            next_at: i64::MAX,
        },
    ]);
    let f = folded(&bytes, NOW);
    let e = f.get("g", "a").unwrap();
    assert!(e.next_at <= NOW + MAX_RETRY_WAIT_SECS + SKEW_SECS);
    assert_eq!(f.due(NOW + MAX_RETRY_WAIT_SECS + SKEW_SECS).len(), 1);
}
