//! The window, escalation, consumption and expiry. (moved out of `src/`, #1249).

use super::support::*;
use tole_core::delegation::{Outcome, Spend};
use tole_core::delegation_approvals::*;
use tole_core::ledger::LedgerStore;

#[test]
fn the_window_moves_up_on_the_clock() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let at = |t| status(&f, &id("a"), T + t);
    assert_eq!(at(0), Status::Pending { level: Some(0) });
    assert_eq!(at(119), Status::Pending { level: Some(0) });
    assert_eq!(at(120), Status::Pending { level: Some(1) });
    assert_eq!(at(239), Status::Pending { level: Some(1) });
    assert_eq!(at(240), Status::Pending { level: None });
    assert_eq!(at(899), Status::Pending { level: None });
    assert_eq!(at(900), Status::Expired(ExpireReason::Timeout));
}

#[test]
fn an_explicit_escalation_moves_up_and_restarts_the_window() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let esc = |from: &str, to: Option<&str>, reason, at| Record::Escalate {
        req: id("a"),
        from: from.into(),
        to: to.map(Into::into),
        reason,
        at,
    };
    let ex = EscalateReason::Explicit;
    // Not the current level, or not the next level: refused.
    let bad = esc("g", None, ex, T + 5);
    assert_eq!(refusal(f.a.append(&f.d, bad)), Refusal::BadEscalation);
    let bad = esc(&f.mid, None, ex, T + 5);
    assert_eq!(refusal(f.a.append(&f.d, bad)), Refusal::BadEscalation);
    let bad = esc("nobody", Some("g"), ex, T + 5);
    assert_eq!(refusal(f.a.append(&f.d, bad)), Refusal::BadEscalation);
    // Right level, wrong target: `to` must be the next level.
    let bad = esc("g", Some("g"), ex, T + 5);
    assert_eq!(refusal(f.a.append(&f.d, bad)), Refusal::BadEscalation);
    // A note must come from a level of the chain too.
    let bad = esc("nobody", None, EscalateReason::Timeout, T + 5);
    assert_eq!(refusal(f.a.append(&f.d, bad)), Refusal::BadEscalation);
    // A clock note does not move anything.
    let note = esc(&f.mid, Some("g"), EscalateReason::Timeout, T + 5);
    f.a.append(&f.d, note).unwrap();
    assert_eq!(
        status(&f, &id("a"), T + 6),
        Status::Pending { level: Some(0) }
    );
    let up = esc(&f.mid, Some("g"), ex, T + 10);
    f.a.append(&f.d, up).unwrap();
    assert_eq!(
        status(&f, &id("a"), T + 11),
        Status::Pending { level: Some(1) }
    );
    // The root's window runs from the escalation, not the request.
    assert_eq!(
        status(&f, &id("a"), T + 129),
        Status::Pending { level: Some(1) }
    );
    assert_eq!(
        status(&f, &id("a"), T + 130),
        Status::Pending { level: None }
    );
    let e = decide_mid(&mut f, &id("a"), Choice::Allow, T + 11);
    assert_eq!(refusal(e), Refusal::NotCurrentLevel);
    // Nothing escalates after a decision.
    decide(&mut f, &id("a"), root(), Choice::Deny, T + 11).unwrap();
    let late = esc("g", None, ex, T + 12);
    assert_eq!(refusal(f.a.append(&f.d, late)), Refusal::Settled);
}

#[test]
fn an_allow_is_consumed_once_by_the_requester() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let kid = f.kid.clone();
    assert_eq!(
        refusal(consume(&mut f, &id("a"), &kid, T + 1)),
        Refusal::NotAllowed
    );
    decide_mid(&mut f, &id("a"), Choice::Allow, T + 2).unwrap();
    let mid_id = f.mid.clone();
    let e = consume(&mut f, &id("a"), &mid_id, T + 3);
    assert_eq!(refusal(e), Refusal::NotRequester);
    let bad = Record::Consume {
        req: id("a"),
        node: kid.clone(),
        fingerprint: "1".repeat(64),
        at: T + 3,
    };
    assert_eq!(refusal(f.a.append(&f.d, bad)), Refusal::Fingerprint);
    consume(&mut f, &id("a"), &kid, T + 3).unwrap();
    assert_eq!(status(&f, &id("a"), T + 4), Status::Consumed);
    // Double consume, also written by a forger straight into the file.
    assert_eq!(
        refusal(consume(&mut f, &id("a"), &kid, T + 4)),
        Refusal::AlreadyConsumed
    );
    let again = Record::Consume {
        req: id("a"),
        node: kid.clone(),
        fingerprint: fp(&f, &id("a")),
        at: T + 5,
    };
    forge(&mut f, &again);
    let e = f.a.state().entry(&id("a")).unwrap();
    assert_eq!((e.replays, e.consumed_at), (1, Some(T + 3)));
}

#[test]
fn a_denied_request_cannot_be_consumed() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    decide_mid(&mut f, &id("a"), Choice::Deny, T + 1).unwrap();
    let kid = f.kid.clone();
    assert_eq!(
        refusal(consume(&mut f, &id("a"), &kid, T + 2)),
        Refusal::NotAllowed
    );
    assert_eq!(status(&f, &id("a"), T + 2), Status::Denied);
}

#[test]
fn no_answer_is_denied() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let end = f.a.state().entry(&id("a")).unwrap().req.expires_at;
    assert_eq!(
        status(&f, &id("a"), end - 1),
        Status::Pending { level: None }
    );
    assert_eq!(
        status(&f, &id("a"), end),
        Status::Expired(ExpireReason::Timeout)
    );
    let e = decide(&mut f, &id("a"), By::Owner, Choice::Allow, end);
    assert_eq!(refusal(e), Refusal::Expired, "a late decision is refused");
    // An allow nobody consumed in time is no allow.
    ask(&mut f, "b", T + 10).unwrap();
    decide(&mut f, &id("b"), By::Owner, Choice::Allow, T + 11).unwrap();
    let end = f.a.state().entry(&id("b")).unwrap().req.expires_at;
    assert_eq!(
        status(&f, &id("b"), end),
        Status::Expired(ExpireReason::Timeout)
    );
    let kid = f.kid.clone();
    assert_eq!(
        refusal(consume(&mut f, &id("b"), &kid, end)),
        Refusal::Expired
    );
    // A denial stays a denial.
    ask(&mut f, "c", T + 20).unwrap();
    decide(&mut f, &id("c"), By::Owner, Choice::Deny, T + 21).unwrap();
    assert_eq!(status(&f, &id("c"), T + 5000), Status::Denied);
}

#[test]
fn the_fold_refuses_a_decision_at_the_expiry_and_after_an_expire_record() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let end = f.a.state().entry(&id("a")).unwrap().req.expires_at;
    // Written straight into the file, at the very second the request ends.
    let late = decide_rec(&f, &id("a"), By::Owner, Choice::Allow, Via::Cli, end);
    forge(&mut f, &late);
    assert!(f.a.state().entry(&id("a")).unwrap().decision.is_none());
    // After an expire record, an earlier-dated decision is refused as well.
    ask(&mut f, "b", T + 1).unwrap();
    let kid = f.kid.clone();
    f.d.settle(&kid, Outcome::Failed, Spend::default(), None, None, T + 2)
        .unwrap();
    let ex = Record::Expire {
        req: id("b"),
        reason: ExpireReason::NodeSettled,
        at: T + 3,
    };
    forge(&mut f, &ex);
    let early = decide_rec(&f, &id("b"), By::Owner, Choice::Allow, Via::Cli, T + 4);
    forge(&mut f, &early);
    assert!(f.a.state().entry(&id("b")).unwrap().decision.is_none());
}

#[test]
fn an_expire_record_cannot_undo_a_denial() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    decide(&mut f, &id("a"), By::Owner, Choice::Deny, T + 1).unwrap();
    let end = f.a.state().entry(&id("a")).unwrap().req.expires_at;
    let ex = Record::Expire {
        req: id("a"),
        reason: ExpireReason::Timeout,
        at: end,
    };
    assert_eq!(refusal(f.a.append(&f.d, ex)), Refusal::Settled);
}

#[test]
fn an_expire_record_only_holds_when_its_reason_does() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let ex = |reason, at| Record::Expire {
        req: id("a"),
        reason,
        at,
    };
    let early = ex(ExpireReason::Timeout, T + 5);
    assert_eq!(refusal(f.a.append(&f.d, early)), Refusal::NoExpiry);
    let running = ex(ExpireReason::NodeSettled, T + 5);
    assert_eq!(refusal(f.a.append(&f.d, running)), Refusal::NoExpiry);
    let end = f.a.state().entry(&id("a")).unwrap().req.expires_at;
    f.a.append(&f.d, ex(ExpireReason::Timeout, end)).unwrap();
    assert_eq!(
        status(&f, &id("a"), T + 5),
        Status::Expired(ExpireReason::Timeout)
    );
}

#[test]
fn a_settled_node_orphans_its_request() {
    let mut f = std_fx();
    let kid = f.kid.clone();
    // One request consumed before the node ends stays consumed.
    ask(&mut f, "z", T).unwrap();
    decide(&mut f, &id("z"), By::Owner, Choice::Allow, T + 1).unwrap();
    consume(&mut f, &id("z"), &kid, T + 2).unwrap();
    ask(&mut f, "a", T + 3).unwrap();
    decide_mid(&mut f, &id("a"), Choice::Allow, T + 4).unwrap();
    ask(&mut f, "d", T + 3).unwrap();
    decide_mid(&mut f, &id("d"), Choice::Deny, T + 4).unwrap();
    f.d.settle(
        &kid,
        Outcome::Failed,
        Spend::default(),
        None,
        Some("x"),
        T + 50,
    )
    .unwrap();
    f.a.refresh(&f.d).unwrap();
    let node_settled = Status::Expired(ExpireReason::NodeSettled);
    assert_eq!(status(&f, &id("a"), T + 51), node_settled);
    assert_eq!(status(&f, &id("z"), T + 51), Status::Consumed);
    assert_eq!(status(&f, &id("d"), T + 51), Status::Denied);
    // The writer refuses to consume or decide for a settled node.
    assert_eq!(
        refusal(consume(&mut f, &id("a"), &kid, T + 51)),
        Refusal::Expired
    );
    let e = decide(&mut f, &id("a"), By::Owner, Choice::Allow, T + 51);
    assert_eq!(refusal(e), Refusal::Expired);
    let ex = Record::Expire {
        req: id("a"),
        reason: ExpireReason::Orphaned,
        at: T + 51,
    };
    f.a.append(&f.d, ex).unwrap();
}

#[test]
fn a_crash_between_decide_and_consume_leaves_no_standing_allow() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    decide_mid(&mut f, &id("a"), Choice::Allow, T + 1).unwrap();
    // The child restarts (a new fold of the same file): still one allow.
    let mut again = Approvals::open(f.store.clone(), &f.d).unwrap();
    assert_eq!(
        again.state().status(&id("a"), &f.d, T + 2),
        Some(Status::Allowed)
    );
    // The node dies: the allow is gone and cannot be consumed.
    let kid = f.kid.clone();
    f.d.settle(&kid, Outcome::Failed, Spend::default(), None, None, T + 3)
        .unwrap();
    again.refresh(&f.d).unwrap();
    assert_eq!(
        again.state().status(&id("a"), &f.d, T + 4),
        Some(Status::Expired(ExpireReason::NodeSettled))
    );
    let rec = Record::Consume {
        req: id("a"),
        node: kid,
        fingerprint: fp(&f, &id("a")),
        at: T + 4,
    };
    let e = again.append(&f.d, rec).unwrap_err();
    assert!(matches!(e, ApprovalError::Refused(Refusal::Expired)), "{e}");
}

#[test]
fn a_crash_after_consume_never_runs_the_call_twice() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    decide_mid(&mut f, &id("a"), Choice::Allow, T + 1).unwrap();
    let kid = f.kid.clone();
    consume(&mut f, &id("a"), &kid, T + 2).unwrap();
    // Crash before the tool ran; the restarted child cannot consume again.
    let mut again = Approvals::open(f.store.clone(), &f.d).unwrap();
    assert_eq!(
        again.state().status(&id("a"), &f.d, T + 3),
        Some(Status::Consumed)
    );
    let rec = Record::Consume {
        req: id("a"),
        node: kid,
        fingerprint: fp(&f, &id("a")),
        at: T + 3,
    };
    let e = again.append(&f.d, rec).unwrap_err();
    assert!(
        matches!(e, ApprovalError::Refused(Refusal::AlreadyConsumed)),
        "{e}"
    );
}

#[test]
fn a_torn_tail_is_never_a_decision_and_is_repaired_by_the_writer() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let rec = decide_rec(&f, &id("a"), By::Owner, Choice::Allow, Via::Cli, T + 1);
    let line = rec.to_line();
    let half = &line.as_bytes()[..line.len() - 5];
    f.store.append(half).unwrap();
    let fresh = Approvals::open(f.store.clone(), &f.d).unwrap();
    assert!(fresh.state().entry(&id("a")).unwrap().decision.is_none());
    assert_eq!(fresh.state().rejected, 0);
    // The next append truncates the half line first.
    ask(&mut f, "b", T + 2).unwrap();
    let bytes = String::from_utf8(f.store.bytes()).unwrap();
    assert!(bytes.ends_with('\n') && !bytes.contains(&line[..line.len() - 5]));
    assert!(f.a.state().entry(&id("a")).unwrap().decision.is_none());
    assert!(f.a.state().entry(&id("b")).is_some());
}

#[test]
fn records_out_of_order_do_nothing() {
    let mut f = std_fx();
    // A decision and a consume written before their request exist.
    let r = req_at(&f, "a", T, |_| {});
    let fpr = r.fingerprint.clone();
    for rec in [
        Record::Decide {
            req: id("a"),
            by: By::Owner,
            verdict: Choice::Allow,
            via: Via::Cli,
            fingerprint: fpr.clone(),
            at: T + 1,
        },
        Record::Consume {
            req: id("a"),
            node: f.kid.clone(),
            fingerprint: fpr.clone(),
            at: T + 2,
        },
    ] {
        forge(&mut f, &rec);
    }
    assert_eq!(f.a.state().rejected, 2);
    f.a.append(&f.d, Record::Request(r)).unwrap();
    let e = f.a.state().entry(&id("a")).unwrap();
    assert!(e.decision.is_none() && e.consumed_at.is_none());
    // A record dated before its request.
    let early = decide_rec(&f, &id("a"), By::Owner, Choice::Allow, Via::Cli, T - 1);
    assert_eq!(refusal(f.a.append(&f.d, early)), Refusal::OutOfOrder);
    // A consume that precedes the decision it relies on.
    decide(&mut f, &id("a"), By::Owner, Choice::Allow, T + 10).unwrap();
    let kid = f.kid.clone();
    assert_eq!(
        refusal(consume(&mut f, &id("a"), &kid, T + 5)),
        Refusal::NotAllowed
    );
}
