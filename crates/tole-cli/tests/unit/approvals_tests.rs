use super::*;

/// Issue #246 regression: an https:// approval URL is loudly
/// refused — never silently downgraded to plaintext (the Bearer
/// token would cross the wire unencrypted).
#[test]
fn https_approval_url_is_refused() {
    let err = http_call("https://127.0.0.1:9/approve", "tok", "GET", "/p", None).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("https://"), "{msg}");
    assert!(msg.contains("plaintext"), "{msg}");
}

fn queue_one(q: &ApprovalQueue, session: &str, tool: &str) -> String {
    q.queue_entry(session, tool, "d", 7, std::path::PathBuf::from("/x"))
}

/// #571: an entry queued during the turn is named, with its row.
#[test]
fn approval_required_body_carries_the_row_queued_during_the_turn() {
    let q = ApprovalQueue::default();
    let mark = q.mark();
    let id = queue_one(&q, "s1", "write_file");
    let b = approval_required_body(&q, "s1", "write_file", mark).unwrap();
    assert_eq!(b["stopReason"], "approval_required");
    assert_eq!(b["approval"]["id"], id.as_str());
    assert_eq!(b["approval"]["tool"], "write_file");
    assert_eq!(b["approval"]["status"], "pending");
}

/// #571: queued during the turn but decided before the lookup ->
/// still `approval_required`, no `approval` key.
#[test]
fn approval_required_body_without_a_pending_row_omits_approval() {
    let q = ApprovalQueue::default();
    let mark = q.mark();
    let id = queue_one(&q, "s1", "write_file");
    q.decide(&id, false);
    let b = approval_required_body(&q, "s1", "write_file", mark).unwrap();
    assert_eq!(b["stopReason"], "approval_required");
    assert!(b.get("approval").is_none(), "{b}");
}

/// #571: a stop that queued nothing (pre-tool hook denial) is `None`,
/// even with an older undecided entry of the same session and tool.
#[test]
fn a_stop_that_queued_nothing_is_not_approval_required() {
    let q = ApprovalQueue::default();
    let stale = queue_one(&q, "s1", "write_file");
    let mark = q.mark();
    assert!(approval_required_body(&q, "s1", "write_file", mark).is_none());
    // The stale entry is still pending and untouched.
    assert_eq!(
        q.peek_pending(&stale).map(|p| p.1),
        Some("write_file".into())
    );
}

/// #571: another session's (or another tool's) entry is never returned.
#[test]
fn approval_required_body_never_leaks_other_sessions() {
    let q = ApprovalQueue::default();
    let mark = q.mark();
    queue_one(&q, "other", "write_file");
    queue_one(&q, "s1", "edit_file");
    assert!(approval_required_body(&q, "s1", "write_file", mark).is_none());
    let own = queue_one(&q, "s1", "write_file");
    queue_one(&q, "other", "write_file");
    let b = approval_required_body(&q, "s1", "write_file", mark).unwrap();
    assert_eq!(b["approval"]["id"], own.as_str());
    assert_eq!(b["approval"]["sessionId"], "s1");
}

/// #571: under concurrent pushes sequence order is insertion order.
#[test]
fn sequence_order_is_insertion_order_under_concurrent_pushes() {
    let q = std::sync::Arc::new(ApprovalQueue::default());
    let handles: Vec<_> = (0..8)
        .map(|t| {
            let q = std::sync::Arc::clone(&q);
            std::thread::spawn(move || {
                for _ in 0..50 {
                    queue_one(&q, &format!("s{t}"), "write_file");
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let seqs: Vec<u64> = q.list(None).iter().map(|e| e.seq).collect();
    assert_eq!(seqs.len(), 400);
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
    assert_eq!(q.mark(), 400);
}

fn write_req<'a>(input: &'a Value) -> tole_core::approval::ToolRequest<'a> {
    tole_core::approval::ToolRequest {
        tool: "write_file",
        risk: tole_core::tool::Risk::Write,
        input,
        description: "write".into(),
        target: None,
        summary: None,
    }
}

/// #1548: a one-shot is spent only by the exact call approved. Two calls whose
/// 64-bit fingerprints collide (forced to 7 here) keep their own grants.
#[test]
fn a_fingerprint_collision_does_not_spend_another_calls_one_shot() {
    let q = ApprovalQueue::default();
    let (a, b) = (json!({"path": "a.rs"}), json!({"path": "b.rs"}));
    let (da, db) = (call_digest("write_file", &a), call_digest("write_file", &b));
    assert_ne!(da, db);
    let id = q.queue_call("s1", &write_req(&a), (7, da.clone()), "/x".into());
    q.decide(&id, true);
    assert!(!q.take_one_shot("s1", 7, Some(&db)), "b spent a's grant");
    assert!(
        !q.take_one_shot("s1", 7, None),
        "a bare fingerprint spent it"
    );
    assert!(q.take_one_shot("s1", 7, Some(&da)));
    assert!(!q.take_one_shot("s1", 7, Some(&da)), "spent once only");
    // the digest ignores key order, as the fingerprint does
    let (x, y) = (json!({"a": 1, "b": 2}), json!({"b": 2, "a": 1}));
    assert_eq!(call_digest("t", &x), call_digest("t", &y));
    assert_ne!(call_digest("t", &x), call_digest("u", &x));
}

/// #1548 end to end: the queue approver lets the approved call run once and
/// queues any other call instead of spending the grant on it.
#[test]
fn the_queue_approver_replays_only_the_approved_call() {
    let q = ApprovalQueue::shared();
    let ap = QueueApprover::new(vec![], q.clone(), "s1", "/x".into());
    let (a, b) = (json!({"path": "a.rs"}), json!({"path": "b.rs"}));
    use tole_core::approval::{Approver, Verdict};
    assert_eq!(ap.decide(&write_req(&a)), Verdict::Deny);
    let id = q.list(Some("s1"))[0].id.clone();
    q.decide(&id, true);
    assert_eq!(ap.decide(&write_req(&b)), Verdict::Deny, "b is not a");
    assert_eq!(ap.decide(&write_req(&a)), Verdict::Allow);
    assert_eq!(ap.decide(&write_req(&a)), Verdict::Deny, "once only");
}
