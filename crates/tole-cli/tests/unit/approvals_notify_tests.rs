//! The notifier (#911) and one-shot tests of the approval queue, split from
//! `approvals_tests.rs` by the 500-line file cap.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn queue_one(q: &ApprovalQueue, session: &str, tool: &str) -> String {
    q.queue_entry(session, tool, "d", 7, std::path::PathBuf::from("/x"))
}

/// A notifier that records every event.
fn recording(q: &ApprovalQueue) -> Arc<Mutex<Vec<ApprovalEvent>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    q.set_notifier(Some(Arc::new(move |e| sink.lock().unwrap().push(e))));
    seen
}

/// Ages every entry by `secs` (as if it had been queued that long ago).
fn age(q: &ApprovalQueue, secs: u64) {
    for e in q.entries.lock().unwrap().iter_mut() {
        e.created_at_ms = e.created_at_ms.saturating_sub(secs * 1000);
    }
}

#[test]
fn a_queued_request_is_announced_once_with_its_entry() {
    let q = ApprovalQueue::default();
    let seen = recording(&q);
    let id = q.queue_entry("s1", "write_file", "write notes.md", 7, "/x".into());
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let ApprovalEvent::Requested(e) = &seen[0] else {
        panic!("{:?}", seen[0])
    };
    assert_eq!(
        (e.id.as_str(), e.session_id.as_str(), e.tool.as_str()),
        (id.as_str(), "s1", "write_file")
    );
    assert_eq!(e.description, "write notes.md");
    assert_eq!(e.seq, 1);
}

#[test]
fn only_the_first_decision_is_announced() {
    let q = ApprovalQueue::default();
    let seen = recording(&q);
    let id = queue_one(&q, "s1", "write_file");
    let first = q.decide(&id, true);
    let again = q.decide(&id, true);
    let flipped = q.decide(&id, false);
    let transitioned = |o: &DecisionOutcome| {
        matches!(
            o,
            DecisionOutcome::Decided {
                transitioned: true,
                ..
            }
        )
    };
    assert!(transitioned(&first));
    assert!(!transitioned(&again) && !transitioned(&flipped));
    // The stored status is what a repeat sees, whatever it asked for.
    assert!(matches!(
        flipped,
        DecisionOutcome::Decided {
            status: ApprovalStatus::Approved,
            ..
        }
    ));
    let seen = seen.lock().unwrap();
    let resolved: Vec<_> = seen
        .iter()
        .filter(|e| matches!(e, ApprovalEvent::Resolved { .. }))
        .collect();
    assert_eq!(resolved.len(), 1, "{seen:?}");
    assert!(matches!(
        resolved[0],
        ApprovalEvent::Resolved {
            status: ApprovalStatus::Approved,
            ..
        }
    ));
}

#[test]
fn a_denial_is_announced_as_denied_and_an_unknown_id_is_silent() {
    let q = ApprovalQueue::default();
    let seen = recording(&q);
    let id = queue_one(&q, "s1", "write_file");
    assert!(matches!(
        q.decide("apr-nope", true),
        DecisionOutcome::Unknown
    ));
    q.decide(&id, false);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "requested + denied only: {seen:?}");
    assert!(matches!(
        &seen[1],
        ApprovalEvent::Resolved {
            status: ApprovalStatus::Denied,
            ..
        }
    ));
}

#[test]
fn an_idle_expiry_is_announced_with_the_full_entry_exactly_once() {
    let q = ApprovalQueue::default();
    let seen = recording(&q);
    let id = q.queue_entry("s1", "write_file", "write notes.md", 7, "/x".into());
    assert_eq!(q.expire_due(), 0, "not due yet");
    age(&q, EXPIRY_SECS + 1);
    // The timer is the only caller: nothing else ran since the entry aged.
    assert_eq!(q.expire_due(), 1);
    assert_eq!(q.expire_due(), 0, "it leaves Pending once");
    let seen = seen.lock().unwrap();
    let expired: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            ApprovalEvent::Resolved { info, status } => Some((info, *status)),
            _ => None,
        })
        .collect();
    assert_eq!(expired.len(), 1, "{seen:?}");
    let (entry, status) = expired[0];
    // The same call expired AND dropped it, yet the copy is complete: the
    // announcement needs its session and tool.
    assert_eq!(status, ApprovalStatus::Expired);
    assert_eq!(
        (
            entry.id.as_str(),
            entry.session_id.as_str(),
            entry.tool.as_str()
        ),
        (id.as_str(), "s1", "write_file")
    );
    assert!(q.list(None).is_empty(), "and it is gone from the queue");
}

#[test]
fn a_lazy_call_announces_the_expiry_it_finds_and_a_late_decision_does_not_repeat_it() {
    let q = ApprovalQueue::default();
    let seen = recording(&q);
    let id = queue_one(&q, "s1", "write_file");
    age(&q, EXPIRY_SECS + 1);
    // Any lazy caller (here: a listing) finds it expired.
    assert!(q.list(None).is_empty());
    assert!(matches!(q.decide(&id, true), DecisionOutcome::Unknown));
    let seen = seen.lock().unwrap();
    let expiries = seen
        .iter()
        .filter(|e| {
            matches!(
                e,
                ApprovalEvent::Resolved {
                    status: ApprovalStatus::Expired,
                    ..
                }
            )
        })
        .count();
    assert_eq!(expiries, 1, "{seen:?}");
}

#[test]
fn a_decision_after_the_expiry_is_not_announced_again() {
    let q = ApprovalQueue::default();
    let seen = recording(&q);
    let id = queue_one(&q, "s1", "write_file");
    // Past its 900 s of life but inside the 900 s the terminal entry stays
    // visible: expired once, still decidable-to-nothing.
    age(&q, EXPIRY_SECS + 1);
    q.expire_due();
    let late = q.decide(&id, true);
    // Dropped in the same call (age > 2x not needed: it was aged past both).
    assert!(!matches!(
        late,
        DecisionOutcome::Decided {
            transitioned: true,
            ..
        }
    ));
    let n = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, ApprovalEvent::Resolved { .. }))
        .count();
    assert_eq!(n, 1);
}

#[test]
fn the_notifier_runs_with_no_queue_lock_held() {
    // Calling back into the queue from the notifier would deadlock if a
    // queue lock were held. Run it on a thread with a deadline, so a
    // regression fails instead of hanging the suite.
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let q = Arc::new(ApprovalQueue::default());
        let calls = Arc::new(AtomicUsize::new(0));
        let (qq, c) = (Arc::clone(&q), Arc::clone(&calls));
        q.set_notifier(Some(Arc::new(move |_| {
            let _ = qq.list(None);
            let _ = qq.mark();
            let _ = qq.peek_pending("x");
            c.fetch_add(1, Ordering::SeqCst);
        })));
        let id = queue_one(&q, "s1", "write_file");
        q.decide(&id, true);
        queue_one(&q, "s1", "edit_file");
        age(&q, EXPIRY_SECS + 1);
        q.expire_due();
        let _ = done_tx.send(calls.load(Ordering::SeqCst));
    });
    let calls = done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("a queue lock was held while the notifier ran");
    assert_eq!(calls, 4, "requested, approved, requested, expired");
}

#[test]
fn a_slow_notifier_does_not_block_other_threads_using_the_queue() {
    let q = Arc::new(ApprovalQueue::default());
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let release_rx = Mutex::new(release_rx);
    q.set_notifier(Some(Arc::new(move |_| {
        let _ = entered_tx.send(());
        // A notifier stuck on something slow.
        let _ = release_rx
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5));
    })));
    let qa = Arc::clone(&q);
    let slow = std::thread::spawn(move || queue_one(&qa, "s1", "write_file"));
    entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    // The entry is visible and the queue usable from another thread while
    // the first one is inside the notifier.
    let started = std::time::Instant::now();
    assert_eq!(q.list(None).len(), 1);
    let _ = q.mark();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the queue was blocked"
    );
    let _ = release_tx.send(());
    slow.join().unwrap();
}

#[test]
fn two_threads_deciding_the_same_entry_announce_it_once() {
    for _ in 0..50 {
        let q = Arc::new(ApprovalQueue::default());
        let seen = recording(&q);
        let id = queue_one(&q, "s1", "write_file");
        let wins = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = [true, false, true, false]
            .into_iter()
            .map(|allow| {
                let (q, id, wins) = (Arc::clone(&q), id.clone(), Arc::clone(&wins));
                std::thread::spawn(move || {
                    if let DecisionOutcome::Decided {
                        transitioned: true, ..
                    } = q.decide(&id, allow)
                    {
                        wins.fetch_add(1, Ordering::SeqCst);
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(wins.load(Ordering::SeqCst), 1, "exactly one transition");
        let n = seen
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, ApprovalEvent::Resolved { .. }))
            .count();
        assert_eq!(n, 1, "exactly one announcement");
    }
}

#[test]
fn a_decision_racing_the_expiry_timer_is_announced_once() {
    for _ in 0..50 {
        let q = Arc::new(ApprovalQueue::default());
        let seen = recording(&q);
        let id = queue_one(&q, "s1", "write_file");
        age(&q, EXPIRY_SECS + 1);
        let (qa, ida) = (Arc::clone(&q), id.clone());
        let decider = std::thread::spawn(move || qa.decide(&ida, true));
        let qb = Arc::clone(&q);
        let timer = std::thread::spawn(move || qb.expire_due());
        decider.join().unwrap();
        timer.join().unwrap();
        let n = seen
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, ApprovalEvent::Resolved { .. }))
            .count();
        assert_eq!(n, 1, "an entry leaves Pending once");
    }
}

#[test]
fn several_expiries_in_one_pass_are_one_event_each_and_a_pass_that_queues_announces_both() {
    let q = ApprovalQueue::default();
    let seen = recording(&q);
    let a = queue_one(&q, "s1", "write_file");
    let b = queue_one(&q, "s2", "edit_file");
    age(&q, EXPIRY_SECS + 1);
    // A new request prunes the two expired ones first: their expiries are
    // announced, then its own request.
    let c = queue_one(&q, "s3", "run_command");
    let seen = seen.lock().unwrap();
    let tags: Vec<String> = seen
        .iter()
        .map(|e| match e {
            ApprovalEvent::Requested(i) => format!("req:{}", i.id),
            ApprovalEvent::Resolved { info, status } => {
                format!("{}:{}", status.as_str(), info.id)
            }
        })
        .collect();
    let expired: std::collections::BTreeSet<_> = tags
        .iter()
        .filter(|t| t.starts_with("expired:"))
        .cloned()
        .collect();
    assert_eq!(
        expired,
        [format!("expired:{a}"), format!("expired:{b}")]
            .into_iter()
            .collect()
    );
    assert_eq!(tags.last().unwrap(), &format!("req:{c}"), "{tags:?}");
}

#[test]
fn an_announcement_carries_no_path_and_debug_hides_the_text() {
    let q = ApprovalQueue::default();
    let seen = recording(&q);
    q.queue_entry(
        "s1",
        "run_command",
        "SECRET-LOOKING-TEXT",
        9,
        "/home/me/.tole/s.jsonl".into(),
    );
    let seen = seen.lock().unwrap();
    let shown = format!("{:?}", seen[0]);
    assert!(!shown.contains("/home/me"), "{shown}");
    assert!(!shown.contains("SECRET-LOOKING-TEXT"), "{shown}");
}

#[test]
fn a_panicking_notifier_changes_nothing_about_the_approval() {
    let q = ApprovalQueue::default();
    q.set_notifier(Some(Arc::new(|_| panic!("a bad notifier"))));
    let id = queue_one(&q, "s1", "write_file");
    assert_eq!(q.peek_pending(&id).map(|p| p.1), Some("write_file".into()));
    let d = q.decide(&id, true);
    assert!(matches!(
        d,
        DecisionOutcome::Decided {
            status: ApprovalStatus::Approved,
            transitioned: true,
            ..
        }
    ));
    // The one-shot was granted: the replay would be allowed.
    assert!(q.take_one_shot("s1", 7, None));
}

#[test]
fn an_approved_session_stays_held_until_the_resume_consumes_it() {
    let q = ApprovalQueue::default();
    let id = queue_one(&q, "s1", "write_file");
    assert!(q.has_pending("s1"));
    q.decide(&id, true);
    // Approved but not yet replayed: still held (the resume window).
    assert!(q.has_pending("s1"));
    assert!(!q.has_pending("other"));
    assert!(q.take_one_shot("s1", 7, None));
    assert!(!q.has_pending("s1"));
}

#[test]
fn revoking_withdraws_the_one_shot() {
    let q = ApprovalQueue::default();
    let id = queue_one(&q, "s1", "write_file");
    q.decide(&id, true);
    q.revoke_one_shot(&id);
    assert!(!q.take_one_shot("s1", 7, None));
    assert!(!q.has_pending("s1"));
}

#[test]
fn with_no_notifier_the_decisions_are_what_they_always_were() {
    let q = ApprovalQueue::default();
    let id = queue_one(&q, "s1", "write_file");
    let d = q.decide(&id, false);
    assert!(matches!(
        d,
        DecisionOutcome::Decided {
            status: ApprovalStatus::Denied,
            transitioned: true,
            ..
        }
    ));
    age(&q, EXPIRY_SECS + 1);
    assert_eq!(q.expire_due(), 0, "a decided entry is not expired");
}

#[test]
fn a_removed_or_replaced_notifier_stops_telling_the_old_one() {
    let q = ApprovalQueue::default();
    let first = recording(&q);
    queue_one(&q, "s1", "write_file");
    let second = recording(&q); // replaces the first
    queue_one(&q, "s1", "edit_file");
    q.set_notifier(None);
    queue_one(&q, "s1", "run_command");
    assert_eq!(first.lock().unwrap().len(), 1);
    assert_eq!(second.lock().unwrap().len(), 1);
}

#[test]
fn a_decided_entry_is_never_announced_as_expired() {
    let q = ApprovalQueue::default();
    let seen = recording(&q);
    let id = queue_one(&q, "s1", "write_file");
    q.decide(&id, true);
    age(&q, EXPIRY_SECS + 1);
    q.expire_due();
    let seen = seen.lock().unwrap();
    assert!(!seen.iter().any(|e| matches!(
        e,
        ApprovalEvent::Resolved {
            status: ApprovalStatus::Expired,
            ..
        }
    )));
}

#[test]
fn a_secret_in_a_description_is_redacted_where_approvals_are_listed() {
    let canary = "approval-canary-secret-7f6e5d4c3b2a";
    tole_core::secrets::add_role_secret("approval_test_canary", canary);
    let q = ApprovalQueue::default();
    let id = q.queue_entry(
        "s1",
        "run_command",
        &format!("curl -H 'Authorization: {canary}' https://example.com"),
        9,
        "/x".into(),
    );
    let row = q.list(None).into_iter().find(|e| e.id == id).unwrap();
    let json = approval_json(&row).to_string();
    assert!(!json.contains(canary), "the secret leaked: {json}");
    assert!(
        json.contains("curl"),
        "the rest of the text is kept: {json}"
    );
    // The stored entry itself is untouched: a decision still replays it.
    assert!(row.description.contains(canary));
}
