//! What the ledger does for the parallel engine and for web searches (#902).

use crate::test_dir::TestDir;
use tole_core::discussion::log::{Ask, DiscussionLog, Next};
use tole_core::discussion::*;
use tole_core::secrets::SecretSet;

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn contract(budget: u64) -> Contract {
    let (criteria, who) = (strs(&["a choice is named"]), strs(&["coder", "ops"]));
    let none = SecretSet::default();
    Contract::new("pick-db", "Which?", &criteria, &who, budget, None, &none).unwrap()
}

fn log(tag: &str, c: Contract) -> (DiscussionLog, TestDir) {
    let d = TestDir::new(&format!("tole-discuss-engines-{tag}"));
    let l = DiscussionLog::at(&d, "pick-db").unwrap();
    l.start(c, 1).unwrap();
    (l, d)
}

fn ask(who: &str, tokens: u64) -> Ask {
    Ask {
        what: format!("participant-{who}"),
        tokens,
        retry_of: None,
    }
}

/// The contract of a sequential discussion without searches is written as
/// before, and an old one reads as one.
#[test]
fn a_default_contract_does_not_name_the_engine() {
    let c = contract(10);
    let text = serde_json::to_string(&c).unwrap();
    assert!(
        !text.contains("parallel") && !text.contains("web"),
        "{text}"
    );
    assert_eq!(serde_json::from_str::<Contract>(&text).unwrap(), c);
    let on = c.with_engine(true, 3).unwrap();
    let text = serde_json::to_string(&on).unwrap();
    assert!(
        text.contains(r#""parallel":true,"web_searches":3"#),
        "{text}"
    );
    assert_eq!(serde_json::from_str::<Contract>(&text).unwrap(), on);
}

#[test]
fn helper_tools_go_with_neither_and_the_searches_are_capped() {
    let tooled = contract(10).with_tools(&strs(&["mcp_a_b"])).unwrap();
    assert!(tooled.clone().with_engine(true, 0).is_err());
    assert!(tooled.clone().with_engine(false, 1).is_err());
    assert!(tooled.with_engine(false, 0).is_ok());
    assert!(contract(10).with_engine(false, MAX_WEB_SEARCHES).is_ok());
    assert!(contract(10)
        .with_engine(false, MAX_WEB_SEARCHES + 1)
        .is_err());
}

#[test]
fn a_batch_is_reserved_whole_or_not_at_all() {
    let (l, _d) = log("batch", contract(1_000));
    let calls = l
        .reserve_all(1, &[ask("coder", 400), ask("ops", 500)], 2)
        .unwrap()
        .unwrap();
    assert_eq!(calls, ["c2", "c3"]);
    assert_eq!(l.state().unwrap().tokens_used, 900);
    // Each fits on its own, together they do not: neither is reserved.
    let both = [ask("coder", 60), ask("ops", 60)];
    let before = l.state().unwrap().last_seq;
    assert_eq!(l.try_reserve_all(1, &both, 3).unwrap(), None);
    assert_eq!(l.state().unwrap().last_seq, before, "nothing recorded");
    let stopped = l.reserve_all(1, &both, 3).unwrap();
    assert_eq!(stopped, Err(Gate::Escalate(Reason::Budget)));
    let st = l.state().unwrap();
    assert_eq!((st.tokens_used, st.reservations.len()), (900, 2));
    assert!(matches!(st.next(), Next::Finish { .. }));
    assert!(l.reserve_all(1, &both, 4).is_err(), "it is stopping");

    let (l, d) = log("batch-bad", contract(1_000));
    let before = std::fs::read(d.join("pick-db.jsonl")).unwrap();
    let retry = Ask {
        retry_of: Some("c9".into()),
        ..ask("ops", 1)
    };
    for bad in [
        vec![ask("coder", 1), ask("coder", 1)],
        vec![ask("coder", 1), ask("No Id", 1)],
        vec![ask("coder", 1), retry],
    ] {
        assert!(l.reserve_all(1, &bad, 2).is_err());
    }
    assert!(
        l.reserve_all(2, &[ask("ops", 1)], 2).is_err(),
        "a round ahead"
    );
    assert_eq!(std::fs::read(d.join("pick-db.jsonl")).unwrap(), before);
}

/// Whoever reserves at once, what is in flight never exceeds the budget.
#[test]
fn batches_reserved_at_once_never_pass_the_budget() {
    let (l, _d) = log("race", contract(1_000));
    let won: usize = std::thread::scope(|s| {
        let hands: Vec<_> = (0..4)
            .map(|_| {
                let l = l.clone();
                s.spawn(move || {
                    let both = [ask("coder", 200), ask("ops", 200)];
                    usize::from(matches!(l.reserve_all(1, &both, 2), Ok(Ok(_))))
                })
            })
            .collect();
        hands.into_iter().map(|h| h.join().unwrap()).sum()
    });
    assert_eq!(won, 2);
    assert_eq!(l.state().unwrap().tokens_used, 800);
}

/// A search is counted per participant for the whole discussion, before it
/// runs; the end of the allowance is an answer, not an escalation.
#[test]
fn searches_are_counted_per_participant_and_run_out_softly() {
    let c = contract(1_000).with_engine(false, 2).unwrap();
    let (l, _d) = log("web", c);
    let first = l.reserve_search(1, "coder", 2).unwrap().unwrap();
    l.settle(&first, 0, 2).unwrap();
    assert!(l.reserve_search(1, "coder", 3).unwrap().is_some());
    // The second never settled (a crash): it counts.
    assert_eq!(l.reserve_search(1, "coder", 4).unwrap(), None);
    assert!(l.reserve_search(1, "ops", 5).unwrap().is_some());
    assert!(l.reserve_search(1, "stranger", 5).is_err());
    let st = l.state().unwrap();
    assert_eq!((st.searches("coder"), st.searches("ops")), (2, 1));
    assert_eq!(st.tokens_used, 0);
    assert!(matches!(st.next(), Next::Contribute { round: 1, .. }));

    let (l, _d) = log("web-off", contract(1_000));
    assert_eq!(l.reserve_search(1, "coder", 2).unwrap(), None);
}
