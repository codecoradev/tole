//! Crashes, torn tails, forged lines and size caps. (moved out of `src/`, #1249).

use super::support::*;
use serde_json::json;
use tole_core::delegation_approvals::*;
use tole_core::ledger::LedgerStore;
use tole_core::tool::Risk;

#[test]
fn a_forged_request_is_ignored() {
    let mut f = std_fx();
    let kid_chain = |f: &Fx| req_at(f, "x", T, |_| {}).chain;
    let good = kid_chain(&f);
    let deadline = f.d.poll(&f.kid).unwrap().budget.deadline;
    type M = Box<dyn Fn(&mut Request)>;
    let g = good.clone();
    let cases: Vec<(&str, M)> = vec![
        (
            "a level marked skipped",
            Box::new({
                let mut c = g.clone();
                c[0].skipped = Some(Skip::OwnerOnly);
                move |r| r.chain = c.clone()
            }),
        ),
        (
            "a level dropped",
            Box::new({
                let c = g[1..].to_vec();
                move |r| r.chain = c.clone()
            }),
        ),
        (
            "levels reordered",
            Box::new({
                let c: Vec<Level> = g.iter().rev().cloned().collect();
                move |r| r.chain = c.clone()
            }),
        ),
        (
            "the requester added",
            Box::new({
                let mut c = g.clone();
                c.insert(
                    0,
                    Level {
                        node: "n9".into(),
                        depth: 9,
                        skipped: None,
                    },
                );
                move |r| r.chain = c.clone()
            }),
        ),
        (
            "an always-owner request with eligible levels",
            Box::new({
                let c = g.clone();
                move |r| {
                    r.secrets = true;
                    r.chain = c.clone();
                }
            }),
        ),
        (
            "fingerprint not hex",
            Box::new(|r| r.fingerprint = "zz".into()),
        ),
        (
            "fingerprint wrong length",
            Box::new(|r| r.fingerprint = "ab".repeat(31)),
        ),
        ("the root asking", Box::new(|r| r.node = "g".into())),
        ("an unknown node", Box::new(|r| r.node = "ghost".into())),
        (
            "a Destructive request",
            Box::new(|r| r.risk = Risk::Destructive),
        ),
        ("a ReadOnly request", Box::new(|r| r.risk = Risk::ReadOnly)),
        ("another goal", Box::new(|r| r.goal = "h".into())),
        ("another session", Box::new(|r| r.session = "sess-x".into())),
        (
            "a NUL in the tool",
            Box::new(|r| r.tool = "write\0file".into()),
        ),
        (
            "a NUL in the target",
            Box::new(|r| r.target = Some("src/a\0.rs".into())),
        ),
        (
            "a window past the node deadline",
            Box::new(move |r| {
                r.at = deadline - 10;
                r.expires_at = deadline + 10;
            }),
        ),
        ("an empty display", Box::new(|r| r.display.clear())),
        ("a bad id", Box::new(|r| r.req = "dap-A B".into())),
        ("a foreign id", Box::new(|r| r.req = "req-1".into())),
        ("no window", Box::new(|r| r.level_secs = 0)),
        (
            "a level window that overflows",
            Box::new(|r| r.level_secs = i64::MAX),
        ),
        (
            "a level window over the cap",
            Box::new(|r| r.level_secs = MAX_APPROVAL_SECS + 1),
        ),
        (
            "a start that overflows the span",
            Box::new(|r| r.at = i64::MIN),
        ),
        ("an empty window", Box::new(|r| r.expires_at = r.at)),
        (
            "a window over the cap",
            Box::new(|r| r.expires_at = r.at + MAX_APPROVAL_SECS + 1),
        ),
        (
            "an oversized stored input",
            Box::new(|r| r.input = json!("x".repeat(MAX_INPUT_BYTES + 1))),
        ),
        (
            "an oversized display",
            Box::new(|r| r.display = "x".repeat(MAX_DISPLAY_BYTES + 1)),
        ),
    ];
    for (i, (name, mutate)) in cases.iter().enumerate() {
        let mut r = req_at(&f, &format!("c{i}"), T, |r| {
            r.fingerprint = "a".repeat(64);
            mutate(r);
        });
        if *name == "the root asking" {
            r.chain.clear(); // the root has no ancestors, so this chain matches
        }
        let before = f.a.state().rejected;
        forge(&mut f, &Record::Request(r.clone()));
        assert!(f.a.state().entry(&r.req).is_none(), "{name} was accepted");
        assert_eq!(f.a.state().rejected, before + 1, "{name}");
    }
}

#[test]
fn a_replayed_log_changes_nothing() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    decide_mid(&mut f, &id("a"), Choice::Allow, T + 1).unwrap();
    let kid = f.kid.clone();
    consume(&mut f, &id("a"), &kid, T + 2).unwrap();
    let log = f.store.bytes();
    f.store.append(&log).unwrap();
    f.a.refresh(&f.d).unwrap();
    // The request id is already used, so the replayed request is ignored and
    // the replayed decision and consume find the request already settled.
    assert_eq!(status(&f, &id("a"), T + 3), Status::Consumed);
    let e = f.a.state().entry(&id("a")).unwrap();
    assert_eq!((e.race_lost, e.replays, f.a.state().rejected), (1, 1, 3));
}

#[test]
fn a_fingerprint_that_does_not_match_the_call_cannot_be_consumed() {
    let mut f = std_fx();
    // The request carries the fingerprint of a different call.
    let other = fingerprint(
        &f.kid,
        "sess-kid",
        "write_file",
        &json!({"p": 1}),
        None,
        "/w",
    );
    let r = req_at(&f, "a", T, |r| r.fingerprint = other.clone());
    f.a.append(&f.d, Record::Request(r)).unwrap();
    decide(&mut f, &id("a"), By::Owner, Choice::Allow, T + 1).unwrap();
    // The child consumes with the fingerprint of the call it is about to run.
    let real = fingerprint(
        &f.kid,
        "sess-kid",
        "write_file",
        &input(),
        Some("src/a.rs"),
        "/w",
    );
    let rec = Record::Consume {
        req: id("a"),
        node: f.kid.clone(),
        fingerprint: real,
        at: T + 2,
    };
    assert_eq!(refusal(f.a.append(&f.d, rec)), Refusal::Fingerprint);
}

#[test]
fn the_record_and_the_log_are_size_capped() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    // A line over the record cap is skipped, whatever it says; the next
    // record still folds.
    let pad = "x".repeat(MAX_RECORD_BYTES);
    let big = Record::Request(req_at(&f, "b", T, |r| r.display = pad.clone()));
    forge(&mut f, &big);
    assert!(f.a.state().entry(&id("b")).is_none());
    assert_eq!(f.a.state().rejected, 1);
    decide(&mut f, &id("a"), By::Owner, Choice::Deny, T + 1).unwrap();
    // Even a request that is otherwise valid: only the line cap stops it.
    let long = Record::Request(req_at(&f, "c", T, |r| {
        r.target = Some("t".repeat(MAX_RECORD_BYTES));
    }));
    assert!(matches!(long, Record::Request(ref r) if r.chain.len() == 2));
    forge(&mut f, &long);
    assert!(f.a.state().entry(&id("c")).is_none());
    // The writer refuses a record over the cap too.
    let mut f2 = std_fx();
    let wide = Record::Request(req_at(&f2, "w", T, |r| {
        r.input = json!({"k": "y".repeat(MAX_INPUT_BYTES - 20)});
        r.display = "d".repeat(MAX_DISPLAY_BYTES);
        r.target = Some("t".repeat(MAX_RECORD_BYTES));
    }));
    let e = f2.a.append(&f2.d, wide).unwrap_err();
    assert!(matches!(e, ApprovalError::RecordTooLarge), "{e}");
    // Past MAX_LOG_BYTES new requests are refused, decisions still land.
    let filler = format!("{}\n", " ".repeat(MAX_RECORD_BYTES - 1));
    let mut ask_ok = std_fx();
    ask(&mut ask_ok, "a", T).unwrap();
    for _ in 0..MAX_LOG_BYTES as usize / filler.len() {
        ask_ok.store.append(filler.as_bytes()).unwrap();
    }
    ask_ok.a.refresh(&ask_ok.d).unwrap();
    let e = ask(&mut ask_ok, "b", T + 1).unwrap_err();
    assert!(matches!(e, ApprovalError::LogFull), "{e}");
    decide(&mut ask_ok, &id("a"), By::Owner, Choice::Deny, T + 2).unwrap();
    // The fold stops reading at the hard cap: a decision past it is not read.
    let mut flood = std_fx();
    ask(&mut flood, "a", T).unwrap();
    for _ in 0..(MAX_LOG_BYTES + (1 << 20)) as usize / filler.len() {
        flood.store.append(filler.as_bytes()).unwrap();
    }
    let late = decide_rec(&flood, &id("a"), By::Owner, Choice::Allow, Via::Cli, T + 1);
    forge(&mut flood, &late);
    assert!(flood.a.state().overflow);
    assert!(flood.a.state().entry(&id("a")).unwrap().decision.is_none());
    let e = decide(&mut flood, &id("a"), By::Owner, Choice::Allow, T + 2).unwrap_err();
    assert!(matches!(e, ApprovalError::LogFull), "{e}");
}

#[test]
fn the_switch_defaults_to_off() {
    assert_eq!(ApprovalsMode::default(), ApprovalsMode::Off);
    let p = |v: &str| serde_json::from_value::<ApprovalsMode>(json!(v));
    assert_eq!(p("off").unwrap(), ApprovalsMode::Off);
    assert_eq!(p("owner").unwrap(), ApprovalsMode::Owner);
    assert_eq!(p("chain").unwrap(), ApprovalsMode::Chain);
    assert!(p("agent").is_err());
}
