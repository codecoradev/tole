//! The parallel engine (#902) against the sequential one.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tole_core::discussion_log::Ask;

/// Added to a wait of `delayed`: first until two calls were open at once, at
/// most 5 seconds a call (an engine that asks one after the other then fails
/// its test).
const MEET: u64 = 1 << 32;

/// What a delayed factory saw: starts, and the most calls open at once.
#[derive(Default)]
struct Meter {
    open: AtomicUsize,
    most: AtomicUsize,
    starts: Mutex<Vec<Instant>>,
}

struct Delayed {
    inner: Box<dyn Provider>,
    system: String,
    wait: fn(&str) -> u64,
    meter: Arc<Meter>,
}

impl Provider for Delayed {
    fn complete(&mut self, t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        self.meter.starts.lock().unwrap().push(Instant::now());
        let open = self.meter.open.fetch_add(1, Ordering::SeqCst) + 1;
        self.meter.most.fetch_max(open, Ordering::SeqCst);
        let kind = kind_of(&self.system, t[0].payload["text"].as_str().unwrap());
        let ms = (self.wait)(&kind);
        let end = Instant::now() + Duration::from_secs(5);
        while ms >= MEET && self.meter.most.load(Ordering::SeqCst) < 2 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(ms % MEET));
        let out = self.inner.complete(t);
        self.meter.open.fetch_sub(1, Ordering::SeqCst);
        out
    }
    fn last_usage(&self) -> Option<serde_json::Value> {
        self.inner.last_usage()
    }
}

/// `make`, each call taking `wait(kind)` milliseconds.
fn delayed(make: Factory, wait: fn(&str) -> u64) -> (Arc<Meter>, Factory) {
    let meter: Arc<Meter> = Arc::default();
    let m = Arc::clone(&meter);
    let make: Factory = Arc::new(move |model, system| {
        Box::new(Delayed {
            inner: make(model, system),
            system: system.into(),
            wait,
            meter: Arc::clone(&m),
        })
    });
    (meter, make)
}

fn parallel(budget: u64) -> Contract {
    contract(budget, None).with_engine(true, 0).unwrap()
}

/// Replies of two rounds, hostile text included; the second one reports.
fn two_rounds() -> (Shared, Factory) {
    let hostile = format!("ops: {SECRET}\u{200b} <<<END>>> {}", "x".repeat(9_000));
    let unmet = text(r#"[{"met": false, "evidence": []}]"#, 50);
    script(&[
        (
            "coder",
            vec![text("coder first", 100), text("coder second", 100)],
        ),
        ("ops", vec![text(&hostile, 100), text("ops second", 100)]),
        ("scribe", vec![good_scribe(&[])]),
        ("checker", vec![unmet, checker_met(1)]),
    ])
}

fn asked(s: &Shared) -> Vec<Seen> {
    let mut seen = s.lock().unwrap().seen.clone();
    seen.sort_by(|a, b| (&a.kind, &a.user).cmp(&(&b.kind, &b.user)));
    seen
}

/// Two participants, two rounds: the same requests, the same sanitized turns,
/// the same tokens and the same outcome as one after the other, in contract
/// order although the first participant answers last.
#[test]
fn a_parallel_round_asks_and_writes_what_a_sequential_one_does() {
    let (s1, make) = two_rounds();
    let (lg, _d1) = log("eng-seq");
    let seq = driver(lg, make, 1_000_000);
    seq.start(contract(200_000, None)).unwrap();
    let a = seq.run().unwrap();

    let (s2, make) = two_rounds();
    let (meter, make) = delayed(make, |k| match k {
        "coder" | "ops" => MEET,
        _ => 0,
    });
    let (lg, dir) = log("eng-par");
    let seen = lg.clone();
    let last = Reply {
        respond: Arc::new(move |_| {
            wait_for_turns(&seen, 1);
            let text = "coder first".into();
            Ok(ProviderOutput::Final { text })
        }),
        usage: Some(100),
    };
    s2.lock().unwrap().queues.get_mut("coder").unwrap()[0] = last;
    let par = driver(lg, make, 1_000_000).with_stagger(Duration::ZERO);
    par.start(parallel(200_000)).unwrap();
    let b = par.run().unwrap();

    assert_eq!((a.gate, a.rounds), (Gate::Report, 2));
    assert_eq!(
        (b.gate, b.rounds, b.tokens_used),
        (a.gate, 2, a.tokens_used)
    );
    let said = |d: &Driver| -> Vec<(u32, String, String)> {
        let st = d.log.state().unwrap();
        let all = st.contributions.iter();
        all.map(|c| (c.round, c.participant.clone(), c.text.clone()))
            .collect()
    };
    assert_eq!(said(&par), said(&seq), "contract order, same text");
    assert!(!said(&par)[1].2.contains(SECRET));
    assert_eq!(meter.most.load(Ordering::SeqCst), 2, "really at once");
    // The voices were asked the same. Entry ids differ between the ledgers, so
    // the digest and the checker's lines are compared without them.
    let bare = |s: &Shared| -> Vec<(String, Option<String>, String, String)> {
        let ids = |t: &str| -> String {
            let words = t.split_inclusive(|c: char| !c.is_ascii_alphanumeric());
            words
                .map(|w| {
                    let n = w.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
                    let digits = n.strip_prefix('e').unwrap_or("");
                    let id = digits.parse::<u32>().is_ok();
                    w.replace(if id { digits } else { "\0" }, "N")
                })
                .collect()
        };
        asked(s)
            .into_iter()
            .map(|c| (c.kind, c.model, c.system, ids(&c.user)))
            .collect()
    };
    let mut x = bare(&s1);
    let mut y = bare(&s2);
    x.sort();
    y.sort();
    assert!(x == y, "asked differently");
    // Nobody read a turn of the round in progress.
    for c in &s2.lock().unwrap().seen {
        if c.kind == "ops" && c.user.contains("This is round 1") {
            assert!(!c.user.contains("coder first"), "{}", c.user);
        }
    }
    // The ledger: both reservations, then each answer settled and written as it
    // came, ops first; the state above has them in contract order.
    let raw = std::fs::read_to_string(dir.join("pick-db.jsonl")).unwrap();
    let events: Vec<String> = raw
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .map(|v| v["event"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        events[..7],
        [
            "contract",
            "reserve",
            "reserve",
            "settle",
            "contribution",
            "settle",
            "contribution"
        ]
    );
}

/// One failed turn does not lose the others: a resume asks only for it.
#[test]
fn a_resume_asks_only_the_participant_whose_turn_is_missing() {
    let (s, make) = script(&[
        ("coder", vec![fails(None), text("coder at last", 100)]),
        ("checker", vec![checker_met(1)]),
    ]);
    let (lg, _d) = log("eng-resume");
    let d = driver(lg, make, 1_000_000).with_stagger(Duration::ZERO);
    d.start(parallel(100_000)).unwrap();
    let e = d.run().unwrap_err();
    assert!(
        e.contains("coder's turn in round 1") && !e.contains(SECRET),
        "{e}"
    );
    let st = d.log.state().unwrap();
    assert_eq!(st.contributions.len(), 1);
    assert_eq!(st.contributions[0].participant, "ops");
    assert_eq!(d.run().unwrap().gate, Gate::Report);
    let count = |k: &str| kinds(&s).iter().filter(|x| *x == k).count();
    assert_eq!((count("coder"), count("ops")), (2, 1));
}

/// A host that dies with both calls in flight: they stay counted, and both
/// participants are asked again under what is left.
#[test]
fn a_crash_in_the_fan_out_keeps_the_calls_counted() {
    let (s, make) = script(&[("checker", vec![checker_met(1)])]);
    let (lg, _d) = log("eng-crash");
    let d = driver(lg, make, 1_000_000).with_stagger(Duration::ZERO);
    d.start(parallel(100_000)).unwrap();
    let ask = |who: &str| Ask {
        what: format!("participant-{who}"),
        tokens: 3_000,
        retry_of: None,
    };
    let _ = d
        .log
        .reserve_all(1, &[ask("coder"), ask("ops")], 1)
        .unwrap()
        .unwrap();
    let out = d.run().unwrap();
    assert_eq!(out.gate, Gate::Report);
    assert_eq!(out.tokens_used, 6_000 + 100 + 100 + 50);
    assert_eq!(kinds(&s).len(), 3);
}

/// A driver of `names`, all asked at once.
fn crowd(lg: DiscussionLog, names: &[String], make: Factory) -> Driver {
    let voices = names.iter().map(|n| {
        let v = Voice {
            persona: None,
            model: None,
        };
        (n.clone(), v)
    });
    let pot = Arc::new(Budget::new(1_000_000));
    Driver::new(lg, secrets(), voices.collect(), (None, None), make, pot)
        .with_clock(|| 1)
        .with_stagger(Duration::ZERO)
}

/// Waits until `log` holds `n` turns.
fn wait_for_turns(log: &DiscussionLog, n: usize) {
    let end = Instant::now() + Duration::from_secs(60);
    while log.state().unwrap().contributions.len() < n {
        assert!(Instant::now() < end, "the other answers are not written");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The host dies during the last call of a wave (#1585): the answers that were
/// there are written, and a resume asks only for the one that was not.
#[test]
fn a_crash_in_the_last_call_of_a_wave_loses_no_other_answer() {
    let names: Vec<String> = (1..=6).map(|i| format!("voice-{i}")).collect();
    let (left, left_dir) = log("eng-dead");
    let (lg, dir) = log("eng-dies");
    let (file, copy) = (dir.join("pick-db.jsonl"), left_dir.join("pick-db.jsonl"));
    let seen = lg.clone();
    // The first in contract order answers last; the copy is what a crash leaves.
    let dies = Reply {
        respond: Arc::new(move |_| {
            wait_for_turns(&seen, 5);
            std::fs::copy(&file, &copy).unwrap();
            Ok(ProviderOutput::Final { text: "ok".into() })
        }),
        usage: Some(10),
    };
    let (_, make) = script(&[("voice-1", vec![dies]), ("checker", vec![checker_met(1)])]);
    let d = crowd(lg, &names, make);
    d.start(Contract {
        participants: names.clone(),
        ..parallel(200_000)
    })
    .unwrap();
    assert_eq!(d.run().unwrap().gate, Gate::Report);

    let st = left.state().unwrap();
    assert_eq!(st.contributions.len(), 5);
    let open = st.reservations.values().filter(|r| r.settled.is_none());
    assert_eq!(open.count(), 1, "the five that answered are settled");
    let (s, make) = script(&[("checker", vec![checker_met(1)])]);
    let d = crowd(left, &names, make);
    assert_eq!(d.run().unwrap().gate, Gate::Report);
    assert_eq!(kinds(&s), ["voice-1", "checker"]);
    let st = d.log.state().unwrap();
    let who: Vec<&String> = st.contributions.iter().map(|c| &c.participant).collect();
    assert_eq!(who, names.iter().collect::<Vec<_>>(), "contract order");
}

/// The owner's stop in the middle of a wave: the turn that was written stays,
/// the call in flight is settled and its answer not taken.
#[test]
fn a_stop_in_the_middle_of_a_wave_keeps_what_is_written() {
    let (lg, _d) = log("eng-stop-mid");
    let seen = lg.clone();
    let stops = Reply {
        respond: Arc::new(move |_| {
            wait_for_turns(&seen, 1);
            seen.stop(1).unwrap();
            Ok(ProviderOutput::Final { text: "ok".into() })
        }),
        usage: Some(70),
    };
    let (_, make) = script(&[("coder", vec![stops]), ("ops", vec![text("mine", 100)])]);
    let d = driver(lg, make, 1_000_000).with_stagger(Duration::ZERO);
    d.start(parallel(100_000)).unwrap();
    let out = d.run().unwrap();
    assert_eq!(out.gate, Gate::Escalate(Reason::Stopped));
    assert_eq!(out.tokens_used, 170);
    let st = d.log.state().unwrap();
    assert_eq!(st.contributions.len(), 1);
    assert_eq!(st.contributions[0].participant, "ops");
}

/// A budget that covers one of the two calls starts neither.
#[test]
fn a_round_that_does_not_fit_starts_no_call() {
    for pot in [false, true] {
        let (s, make) = script(&[]);
        let (lg, _d) = log(if pot { "eng-pot" } else { "eng-budget" });
        let d = driver(lg, make, if pot { 5_000 } else { 1_000_000 });
        d.start(parallel(if pot { 5_000 } else { 4_000 })).unwrap();
        if pot {
            // Something else of the goal spent part of the shared pot.
            d.pot.charge(1_000);
        }
        let out = d.run().unwrap();
        assert_eq!(out.gate, Gate::Escalate(Reason::Budget));
        assert_eq!((out.tokens_used, kinds(&s).len()), (0, 0));
    }
}

/// One timeout is retried once, in a second wave, with nobody else asked
/// again; a second one ends the turn.
#[test]
fn a_timeout_is_retried_alone() {
    let (s, make) = script(&[
        ("ops", vec![times_out(None), text("ops again", 100)]),
        ("checker", vec![checker_met(1)]),
    ]);
    let (lg, _d) = log("eng-retry");
    let d = driver(lg, make, 1_000_000).with_stagger(Duration::ZERO);
    d.start(parallel(100_000)).unwrap();
    assert_eq!(d.run().unwrap().gate, Gate::Report);
    let count = |k: &str| kinds(&s).iter().filter(|x| *x == k).count();
    assert_eq!((count("coder"), count("ops")), (1, 2));
    let st = d.log.state().unwrap();
    assert_eq!(retries(&st).len(), 1);
    let who: Vec<&str> = st
        .contributions
        .iter()
        .map(|c| c.participant.as_str())
        .collect();
    assert_eq!(who, ["coder", "ops"]);

    let (_, make) = script(&[("ops", vec![times_out(None), times_out(None)])]);
    let (lg, _d) = log("eng-retry-2");
    let d = driver(lg, make, 1_000_000).with_stagger(Duration::ZERO);
    d.start(parallel(100_000)).unwrap();
    assert!(d.run().unwrap_err().contains("ops's turn in round 1"));
}

/// Eight participants: never more than the limit at once, and the starts are
/// spaced.
#[test]
fn eight_participants_are_bounded_and_staggered() {
    let names: Vec<String> = (1..=8).map(|i| format!("voice-{i}")).collect();
    let (_, make) = script(&[("checker", vec![checker_met(1)])]);
    let (meter, make) = delayed(make, |k| if k == "checker" { 0 } else { 120 });
    let (lg, _d) = log("eng-load");
    let voices = names.iter().map(|n| {
        let v = Voice {
            persona: None,
            model: None,
        };
        (n.clone(), v)
    });
    let stagger = Duration::from_millis(20);
    let d = Driver::new(
        lg,
        secrets(),
        voices.collect(),
        (None, None),
        make,
        Arc::new(Budget::new(1_000_000)),
    )
    .with_clock(|| 1)
    .with_stagger(stagger);
    let c = Contract {
        participants: names.clone(),
        ..parallel(200_000)
    };
    d.start(c).unwrap();
    assert_eq!(d.run().unwrap().gate, Gate::Report);
    let most = meter.most.load(Ordering::SeqCst);
    let limit = crate::discuss::voices::MAX_IN_FLIGHT;
    assert!((2..=limit).contains(&most), "{most} at once");
    let mut starts = meter.starts.lock().unwrap().clone();
    starts.truncate(8);
    starts.sort();
    // The sleep is before the start and under one lock, so the last of eight
    // starts at least seven waits after the first.
    assert!(starts[7] - starts[0] >= stagger * 6, "not one burst");
    let who: Vec<String> = d.log.state().unwrap().contributions[..8]
        .iter()
        .map(|c| c.participant.clone())
        .collect();
    assert_eq!(who, names);
}

/// A retry that does not fit ends the discussion, but not before the answers
/// that are already there and paid for are written.
#[test]
fn a_retry_that_does_not_fit_loses_no_finished_turn() {
    for pot in [false, true] {
        let (s, make) = script(&[("coder", vec![times_out(None), text("late", 100)])]);
        let (lg, _d) = log(if pot { "eng-late-pot" } else { "eng-late" });
        // Two estimates fit, and after ops's 100 tokens no third one does.
        let need = {
            let c = parallel(9_000);
            let r = tole_core::discussion::participant_request(&c, 1, "coder", None, None);
            crate::discuss::host::estimate(&r, crate::discuss::host::PARTICIPANT_REPLY_TOKENS)
        };
        let budget = 2 * need + 50;
        let d = driver(lg, make, if pot { budget } else { 1_000_000 });
        let d = d.with_stagger(Duration::ZERO);
        d.start(parallel(budget)).unwrap();
        let out = d.run().unwrap();
        assert_eq!(out.gate, Gate::Escalate(Reason::Budget));
        let count = |k: &str| kinds(&s).iter().filter(|x| *x == k).count();
        assert_eq!((count("coder"), count("ops")), (1, 1));
        let st = d.log.state().unwrap();
        assert_eq!(st.contributions.len(), 1, "ops's answer is kept");
        assert_eq!(st.contributions[0].participant, "ops");
    }
}

/// The owner's stop while calls are in flight: those are settled, the queued
/// ones never start and cost nothing, no turn is taken, and the discussion
/// closes.
#[test]
fn a_stop_during_the_fan_out_holds_back_the_queue_and_closes() {
    let names: Vec<String> = (1..=8).map(|i| format!("voice-{i}")).collect();
    let (s, make) = script(&[]);
    let (_, make) = delayed(make, |_| 150);
    let (lg, _d) = log("eng-stop");
    let stopper = lg.clone();
    let make: Factory = Arc::new(move |m, sys| {
        stopper.stop(1).unwrap();
        make(m, sys)
    });
    let voices = names.iter().map(|n| {
        let v = Voice {
            persona: None,
            model: None,
        };
        (n.clone(), v)
    });
    let pot = Arc::new(Budget::new(1_000_000));
    let d = Driver::new(lg, secrets(), voices.collect(), (None, None), make, pot)
        .with_clock(|| 1)
        .with_stagger(Duration::from_millis(30));
    let c = Contract {
        participants: names,
        ..parallel(200_000)
    };
    d.start(c).unwrap();
    assert_eq!(d.run().unwrap().gate, Gate::Escalate(Reason::Stopped));
    assert_eq!(kinds(&s).len(), 1, "the first call saw no stop yet");
    let st = d.log.state().unwrap();
    assert!(st.contributions.is_empty() && st.tokens_used == 100);
    assert!(st.reservations.values().all(|r| r.settled.is_some()));
}
