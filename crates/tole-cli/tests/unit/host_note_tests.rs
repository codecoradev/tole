//! An owner note another process writes while this driver is asking (#1078):
//! no request that is older than the note is sent after it.

use super::*;
use std::cell::RefCell;

const NOTE: &str = "it must be cheap";

/// The user text of coder's calls, in order.
fn asked(s: &Shared) -> Vec<String> {
    let s = s.lock().unwrap();
    let coder = s.seen.iter().filter(|c| c.kind == "coder");
    coder.map(|c| c.user.clone()).collect()
}

/// The note lands while coder's call is in flight and that call times out: the
/// old request is not retried, coder is asked anew with the note, and nobody
/// spoke without it, so the round reports.
#[test]
fn a_timed_out_call_is_asked_anew_and_not_retried_after_a_note() {
    let (lg, _d) = log("note-retry");
    let other = lg.clone();
    let slow = Reply {
        respond: Arc::new(move |_| {
            other.note(NOTE, 1).unwrap();
            Err("timeout: global".into())
        }),
        usage: None,
    };
    let (s, make) = script(&[
        ("coder", vec![slow, text("sqlite", 100)]),
        ("checker", vec![checker_met(1)]),
    ]);
    let d = driver(lg, make, 1_000_000);
    d.start(contract(100_000, None)).unwrap();
    let out = d.run().unwrap();
    assert_eq!((out.gate, out.rounds), (Gate::Report, 1));
    let asked = asked(&s);
    assert_eq!(asked.len(), 2);
    assert!(!asked[0].contains(NOTE) && asked[1].contains(NOTE));
    assert!(retries(&d.log.state().unwrap()).is_empty());
}

thread_local! {
    /// What the next look at the clock writes a note to.
    static LATE: RefCell<Option<DiscussionLog>> = const { RefCell::new(None) };
}

/// The driver reads the clock between building a request and reserving its
/// call: a note written there is one the reservation is newer than, although
/// the request does not hold it.
fn clock_with_a_note() -> u64 {
    if let Some(l) = LATE.with(|l| l.borrow_mut().take()) {
        l.note(NOTE, 1).unwrap();
    }
    1
}

#[test]
fn a_request_built_before_a_note_is_given_back_and_not_sent() {
    let (s, make) = script(&[("checker", vec![checker_met(1)])]);
    let (lg, _d) = log("note-overtaken");
    let d = driver(lg.clone(), make, 1_000_000).with_clock(clock_with_a_note);
    d.start(contract(100_000, None)).unwrap();
    LATE.with(|l| *l.borrow_mut() = Some(lg));
    let out = d.run().unwrap();
    assert_eq!((out.gate, out.rounds), (Gate::Report, 1));
    let asked = asked(&s);
    assert_eq!(asked.len(), 1, "the old request was not sent");
    assert!(asked[0].contains(NOTE));
    let st = d.log.state().unwrap();
    let coder = st.reservations.values();
    let coder: Vec<_> = coder.filter(|r| r.what == "participant-coder").collect();
    assert_eq!(coder.len(), 2);
    let back = |r: &&&_| {
        let r: &tole_core::discussion_log::Reservation = r;
        r.settled == Some(0) && r.charged.is_none()
    };
    assert_eq!(coder.iter().filter(back).count(), 1, "given back");
}

/// The parallel engine: ops answered without the note, coder's call timed out
/// around it. ops's turn is kept, coder is asked anew, and as ops did not read
/// the note one more round follows.
#[test]
fn a_parallel_round_keeps_the_ended_turns_and_asks_the_others_anew() {
    let (lg, _d) = log("note-parallel");
    let other = lg.clone();
    let slow = Reply {
        respond: Arc::new(move |_| {
            other.note(NOTE, 1).unwrap();
            Err("timeout: global".into())
        }),
        usage: None,
    };
    let (s, make) = script(&[
        ("coder", vec![slow]),
        ("checker", vec![checker_met(1), checker_met(1)]),
    ]);
    let d = driver(lg, make, 1_000_000).with_stagger(std::time::Duration::ZERO);
    d.start(contract(100_000, None).with_engine(true, 0).unwrap())
        .unwrap();
    let out = d.run().unwrap();
    assert_eq!((out.gate, out.rounds), (Gate::Report, 2));
    let coder = asked(&s);
    assert_eq!(coder.len(), 3);
    assert!(!coder[0].contains(NOTE) && coder[1].contains(NOTE));
    let st = d.log.state().unwrap();
    assert!(retries(&st).is_empty() && st.note_unheard(1) && !st.note_unheard(2));
    let ops = kinds(&s).iter().filter(|k| *k == "ops").count();
    assert_eq!(ops, 2, "once a round");

    // Built before the note, reserved after it: the wave is given back whole.
    let (s, make) = script(&[("checker", vec![checker_met(1)])]);
    let (lg, _d) = log("note-parallel-late");
    let d = driver(lg.clone(), make, 1_000_000)
        .with_clock(clock_with_a_note)
        .with_stagger(std::time::Duration::ZERO);
    d.start(contract(100_000, None).with_engine(true, 0).unwrap())
        .unwrap();
    LATE.with(|l| *l.borrow_mut() = Some(lg));
    assert_eq!(d.run().unwrap().rounds, 1);
    assert_eq!(kinds(&s).len(), 3);
    assert!(asked(&s)[0].contains(NOTE));
    let st = d.log.state().unwrap();
    let back = st.reservations.values().filter(|r| r.settled == Some(0));
    assert_eq!(back.count(), 2);
}
