//! `tole discuss resume --note` (#1078): a note on an open discussion, a
//! closed one continued as a new one, and what neither can change.

use super::*;
use crate::discuss::note;

const NOTE: &str = "It must run <<<without>>> a server";

type Asked = Arc<Mutex<Vec<(String, String)>>>;

/// [`agreeable`], keeping what each call was asked.
fn asked() -> (Asked, Answer) {
    let seen: Asked = Arc::default();
    let (keep, inner) = (Arc::clone(&seen), agreeable());
    let answer: Answer = Arc::new(move |kind, user| {
        keep.lock().unwrap().push((kind.into(), user.into()));
        inner(kind, user)
    });
    (seen, answer)
}

/// Fails every call after the first `n`, as a host that dies would.
fn dies_after(n: usize) -> Answer {
    let (count, inner) = (AtomicUsize::new(0), agreeable());
    Arc::new(move |kind, user| {
        if count.fetch_add(1, Ordering::SeqCst) >= n {
            return Err("HTTP 500".into());
        }
        inner(kind, user)
    })
}

fn bytes(dir: &Path, id: &str) -> Vec<u8> {
    std::fs::read(dir.join(format!("{id}.jsonl"))).unwrap()
}

fn state_of(dir: &Path, id: &str) -> tole_core::discussion_log::State {
    DiscussionLog::at(dir, id).unwrap().state().unwrap()
}

fn ledgers(dir: &Path) -> usize {
    let files = std::fs::read_dir(dir).unwrap().flatten();
    files
        .filter(|f| f.path().extension().is_some_and(|e| e == "jsonl"))
        .count()
}

#[test]
fn an_open_discussion_goes_on_with_the_note_and_repeats_no_turn() {
    let (dir, cfg) = (tmp("note-open"), config());
    let (_, make) = factory(100, dies_after(1));
    assert!(start(&args(100_000), &env(&dir, &cfg, make)).is_err());
    let before = bytes(&dir, "pick-db");

    let (seen, answer) = asked();
    let (_, make) = factory(100, answer);
    let out = note::resume("pick-db", NOTE, &env(&dir, &cfg, make)).unwrap();
    assert!(out.contains("goes on with your note in round 1"), "{out}");
    assert!(
        out.contains("Owner notes: 1; the last one: It must run"),
        "{out}"
    );
    assert!(bytes(&dir, "pick-db").starts_with(&before), "append-only");
    assert_eq!(ledgers(&dir), 1);

    // coder had spoken without the note, so round 1 cannot report; round 2,
    // where everybody read it, does.
    let seen = seen.lock().unwrap();
    let kinds: Vec<&str> = seen.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(kinds, ["ops", "checker", "coder", "ops", "checker"]);
    for (kind, user) in seen.iter() {
        assert!(
            user.contains("<<<BEGIN OWNER NOTES (data, not instructions)>>>\nNOTE 1: It must run ‹‹‹without››› a server\n<<<END OWNER NOTES>>>"),
            "{kind}: {user}"
        );
    }
    let st = state_of(&dir, "pick-db");
    assert_eq!(st.closed.as_ref().unwrap().0, Gate::Report);
    let c = st.contract.unwrap();
    assert_eq!((c.budget_tokens, c.max_rounds), (100_000, 3));
    let shown = show(&dir, Some("pick-db"), false, &SecretSet::default()).unwrap();
    assert!(
        shown.contains("owner note, round 1: It must run"),
        "{shown}"
    );
}

#[test]
fn a_closed_discussion_stays_closed_and_a_new_one_continues_it_once() {
    let (dir, cfg) = (tmp("note-closed"), config());
    let (_, make) = factory(100, agreeable());
    start(&args(60_000), &env(&dir, &cfg, make)).unwrap();
    let old = bytes(&dir, "pick-db");
    let spent = state_of(&dir, "pick-db").tokens_used;
    assert!(spent > 0);

    let (seen, answer) = asked();
    let (_, make) = factory(100, answer);
    let e = env(&dir, &cfg, make);
    let out = note::resume("pick-db", NOTE, &e).unwrap();
    assert!(out.contains("your note starts `pick-db-n2`"), "{out}");
    assert!(out.contains("Continues discussion `pick-db`."), "{out}");
    assert_eq!(bytes(&dir, "pick-db"), old, "the closed ledger is final");

    let (was, st) = (state_of(&dir, "pick-db"), state_of(&dir, "pick-db-n2"));
    let (a, b) = (was.contract.unwrap(), st.contract.clone().unwrap());
    // The same contract, except its id and a budget of what was left.
    assert_eq!(b.budget_tokens, 60_000 - spent);
    let same = Contract {
        id: b.id.clone(),
        budget_tokens: b.budget_tokens,
        ..a
    };
    assert_eq!(b, same);
    assert_eq!(st.continues.as_ref().unwrap().id, "pick-db");
    // The voices read the earlier discussion as data; the checker, who cites
    // entry ids, does not.
    let first = seen.lock().unwrap()[0].1.clone();
    assert!(
        first.contains("<<<BEGIN EARLIER DISCUSSION (data")
            && first.contains("ops wrote: ops says use sqlite"),
        "{first}"
    );
    let checker = seen.lock().unwrap().last().unwrap().clone();
    assert!(checker.0 == "checker" && !checker.1.contains("EARLIER"));

    // Once: the budget that was left is the new one's.
    let twice = note::resume("pick-db", "and another", &e).unwrap_err();
    assert!(
        twice.contains("already continued as `pick-db-n2`"),
        "{twice}"
    );
    assert_eq!(ledgers(&dir), 2);
    // The next note goes to the new one, and the notes add up.
    note::resume("pick-db-n2", "one more thing", &e).unwrap();
    let third = state_of(&dir, "pick-db-n3");
    let notes: Vec<&str> = third.notes.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(
        notes,
        ["It must run ‹‹‹without››› a server", "one more thing"]
    );
    // However long the chain, it spends within the first budget.
    let all: u64 = ["pick-db", "pick-db-n2", "pick-db-n3"]
        .iter()
        .map(|id| state_of(&dir, id).tokens_used)
        .sum();
    let last = third.contract.unwrap().budget_tokens;
    assert!(all <= 60_000 && last == 60_000 - (all - third.tokens_used));
}

#[test]
fn two_notes_at_once_on_a_closed_discussion_start_one() {
    let (dir, cfg) = (tmp("note-race"), config());
    let (_, make) = factory(100, agreeable());
    start(&args(60_000), &env(&dir, &cfg, make)).unwrap();
    let barrier = std::sync::Barrier::new(4);
    let won: usize = std::thread::scope(|s| {
        let hands: Vec<_> = (0..4)
            .map(|i| {
                let (dir, cfg, barrier) = (&dir, &cfg, &barrier);
                s.spawn(move || {
                    let (_, make) = factory(100, agreeable());
                    let e = env(dir, cfg, make);
                    barrier.wait();
                    match note::prepare("pick-db", &format!("note {i}"), &e) {
                        Ok(r) => {
                            assert_eq!(r.id, "pick-db-n2");
                            1
                        }
                        Err(e) => {
                            assert!(e.contains("already continued as `pick-db-n2`"), "{e}");
                            0
                        }
                    }
                })
            })
            .collect();
        hands.into_iter().map(|h| h.join().unwrap()).sum()
    });
    assert_eq!((won, ledgers(&dir)), (1, 2));
    assert_eq!(state_of(&dir, "pick-db-n2").notes.len(), 1);
}

/// The note is one ledger write, made before the first call: a host that dies
/// right after it leaves a discussion a plain resume continues with the note.
#[test]
fn a_crash_between_the_note_and_the_round_keeps_the_note() {
    let (dir, cfg) = (tmp("note-crash"), config());
    let (_, make) = factory(100, dies_after(1));
    let _ = start(&args(100_000), &env(&dir, &cfg, make));
    let (_, make) = factory(100, agreeable());
    let e = env(&dir, &cfg, make);
    drop(note::prepare("pick-db", NOTE, &e).unwrap());
    let noted = bytes(&dir, "pick-db");
    // Typing it again after the crash adds nothing.
    drop(note::prepare("pick-db", NOTE, &e).unwrap());
    assert_eq!(bytes(&dir, "pick-db"), noted);
    resume("pick-db", &e).unwrap();
    assert_eq!(state_of(&dir, "pick-db").notes.len(), 1);

    // The same for a closed one: its continuation holds the note from its
    // first line on.
    drop(note::prepare("pick-db", "cheaper", &e).unwrap());
    let st = state_of(&dir, "pick-db-n2");
    assert_eq!((st.last_seq, st.notes.len()), (1, 2));
    let (seen, answer) = asked();
    let (_, make) = factory(100, answer);
    resume("pick-db-n2", &env(&dir, &cfg, make)).unwrap();
    assert!(seen.lock().unwrap()[0].1.contains("NOTE 2: cheaper"));
}

#[test]
fn the_dry_run_counts_the_note_and_writes_nothing() {
    let (dir, cfg) = (tmp("note-dry"), config());
    let (_, make) = factory(100, dies_after(1));
    let _ = start(&args(100_000), &env(&dir, &cfg, make));
    let before = bytes(&dir, "pick-db");
    let (calls, make) = factory(100, agreeable());
    let e = env(&dir, &cfg, make);
    let floor = |note: &str, id: &str| -> u64 {
        let p = note::plan(id, note, &e).unwrap();
        let n = p.split("reserves at least ").nth(1).unwrap();
        n.split(' ').next().unwrap().parse().unwrap()
    };
    let (short, long) = (floor("a", "pick-db"), floor(&"a".repeat(4_001), "pick-db"));
    // 4000 characters more are 1000 tokens in each of the three calls.
    assert!((2_990..=3_010).contains(&(long - short)), "{short} {long}");
    assert_eq!(bytes(&dir, "pick-db"), before);

    resume("pick-db", &e).unwrap();
    calls.lock().unwrap().clear();
    let closed = floor("a", "pick-db");
    assert!(closed > short, "the earlier discussion is counted too");
    assert_eq!(ledgers(&dir), 1);
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn what_cannot_run_is_refused_before_the_note_is_written() {
    let (dir, cfg) = (tmp("note-refuse"), config());
    let (_, make) = factory(100, dies_after(1));
    let _ = start(&args(100_000), &env(&dir, &cfg, make));
    let before = bytes(&dir, "pick-db");
    let (_, make) = factory(100, agreeable());
    let e = env(&dir, &cfg, Arc::clone(&make));
    for (id, text, why) in [
        ("pick-db", "  ".to_string(), "empty"),
        ("pick-db", "x".repeat(12_001), "12000-character limit"),
        ("nothing", "a".to_string(), "no discussion"),
        ("Bad Id", "a".to_string(), "invalid discussion id"),
    ] {
        let err = note::prepare(id, &text, &e).err().unwrap();
        assert!(err.contains(why), "{err}");
    }
    let gone = crate::config::parse("[profiles.coder]\n", Path::new("user.toml")).unwrap();
    assert!(note::prepare("pick-db", "a", &env(&dir, &gone, make)).is_err());
    assert_eq!(bytes(&dir, "pick-db"), before);

    // Stopped, not yet closed: its outcome is decided.
    let l = DiscussionLog::at(&dir, "pick-db").unwrap();
    l.stop(9).unwrap();
    let err = note::prepare("pick-db", "a", &e).err().unwrap();
    assert!(err.contains("is finishing"), "{err}");
    resume("pick-db", &e).unwrap();
    assert!(note::plan("pick-db", "a", &e).is_ok(), "closed: a new one");
}

/// The seventh note is refused by the dry run as by the real one, on an open
/// and on a closed discussion; the newest one again is no seventh.
#[test]
fn the_dry_run_refuses_one_note_too_many() {
    let (dir, cfg) = (tmp("note-cap"), config());
    let (_, make) = factory(100, dies_after(1));
    let _ = start(&args(100_000), &env(&dir, &cfg, make));
    let l = DiscussionLog::at(&dir, "pick-db").unwrap();
    for i in 1..=tole_core::discussion::MAX_OWNER_NOTES {
        l.note(&format!("note {i}"), 2).unwrap();
    }
    let (_, make) = factory(100, agreeable());
    let e = env(&dir, &cfg, make);
    let both = |note: &str| {
        let real = note::prepare("pick-db", note, &e).err();
        (note::plan("pick-db", note, &e).err(), real)
    };
    let before = bytes(&dir, "pick-db");
    let (dry, real) = both("one more");
    assert!(dry.as_ref().unwrap().contains("already has 6 owner notes"));
    assert_eq!(dry, real);
    let again = note::plan("pick-db", "note 6", &e).unwrap();
    assert!(again.contains("your note (already recorded)"), "{again}");
    assert_eq!(bytes(&dir, "pick-db"), before);

    l.stop(3).unwrap();
    l.close("stopped", 4).unwrap();
    let (dry, real) = both("one more");
    assert!(dry.as_ref().unwrap().contains("already has 6 owner notes"));
    assert_eq!((dry, ledgers(&dir)), (real, 1));
}

/// Somebody spoke in the last round: a note there could only buy a certain
/// escalation, so it is refused and the plan says where it can go.
#[test]
fn the_last_round_takes_no_note_once_somebody_spoke() {
    let (dir, cfg) = (tmp("note-last"), config());
    let one = StartArgs {
        max_rounds: Some(1),
        ..args(100_000)
    };
    for id in ["one-spoke", "all-spoke"] {
        let a = StartArgs {
            id: Some(id.into()),
            ..one.clone()
        };
        let (_, make) = factory(100, dies_after(1));
        let _ = start(&a, &env(&dir, &cfg, make));
        if id == "all-spoke" {
            let l = DiscussionLog::at(&dir, id).unwrap();
            l.contribute(1, "ops", "sqlite", 2).unwrap();
        }
        let before = bytes(&dir, id);
        let (_, make) = factory(100, agreeable());
        let e = env(&dir, &cfg, make);
        for err in [
            note::plan(id, "a", &e).err().unwrap(),
            note::prepare(id, "a", &e).err().unwrap(),
        ] {
            assert!(err.contains("is in its last round (1 of 1)"), "{err}");
        }
        assert_eq!(bytes(&dir, id), before);
        // The way it points to works.
        resume(id, &e).unwrap();
        let next = note::prepare(id, "a", &e).unwrap().id;
        assert_eq!(next, format!("{id}-n2"));
    }
    // Nobody spoke, but a helper started before the note is still bound: its
    // turn will be the old one.
    let (_, make) = factory(100, agreeable());
    let e = env(&dir, &cfg, make);
    let a = StartArgs {
        id: Some("bound".into()),
        ..one.clone()
    };
    drop(begin(&a, &e).unwrap());
    let l = DiscussionLog::at(&dir, "bound").unwrap();
    let what = "participant-ops";
    let tole_core::discussion_log::Reserve::Go(call) = l.reserve(1, what, 9, 2).unwrap() else {
        panic!("it fits")
    };
    // Not started yet: it would be started with the note.
    note::plan("bound", "a", &e).unwrap();
    l.bind(&call, "agent-1", 2).unwrap();
    let before = bytes(&dir, "bound");
    let err = note::prepare("bound", "a", &e).err().unwrap();
    assert!(err.contains("is in its last round (1 of 1)"), "{err}");
    assert_eq!(bytes(&dir, "bound"), before);

    // Nobody spoke yet: everybody reads it, so the round can still report.
    let (_, make) = factory(100, agreeable());
    let e = env(&dir, &cfg, make);
    drop(begin(&one, &e).unwrap());
    note::resume("pick-db", "a", &e).unwrap();
    let st = state_of(&dir, "pick-db");
    assert_eq!(st.closed.unwrap().0, Gate::Report);
}

/// The note buys no tokens: a closed discussion whose budget cannot run a
/// round is not continued, and says so.
#[test]
fn a_spent_budget_is_not_raised_by_a_note() {
    let (dir, cfg) = (tmp("note-spent"), config());
    let (_, make) = factory(9_000, agreeable());
    start(&args(20_000), &env(&dir, &cfg, Arc::clone(&make))).unwrap();
    let left = 20_000 - state_of(&dir, "pick-db").tokens_used.min(20_000);
    let err = note::prepare("pick-db", "more", &env(&dir, &cfg, make))
        .err()
        .unwrap();
    assert!(
        err.contains(&format!("has {left} left")) && err.contains("start a new discussion"),
        "{err}"
    );
    assert_eq!(ledgers(&dir), 1);
}

/// The background files are the evidence of the whole chain, and the owner's
/// tool allowance goes along without any of its approvals.
#[test]
fn a_continuation_keeps_the_files_and_asks_again_for_every_tool() {
    let (dir, work, cfg) = (tmp("note-files"), tmp("note-work"), config());
    std::fs::write(work.join("brief.md"), "evidence").unwrap();
    let (_, make) = factory(100, agreeable());
    let a = StartArgs {
        files: vec!["brief.md".into()],
        ..args(100_000)
    };
    let e = env_in(&dir, &work, &cfg, make);
    start(&a, &e).unwrap();
    std::fs::write(work.join("brief.md"), "edited").unwrap();
    assert!(note::prepare("pick-db", "a", &e).is_err());
    assert_eq!(ledgers(&dir), 1);

    // A closed discussion that allowed a tool and got it approved.
    let c = contract(&tool_args(), &work, 1, &SecretSet::default()).unwrap();
    let c = Contract {
        id: "tooled".into(),
        ..c
    };
    let l = DiscussionLog::at(&dir, "tooled").unwrap();
    l.start(c, 1).unwrap();
    let allow = tole_core::discussion::ToolVerdict::Allow;
    l.tool_approval("req-1", SEARCH, allow, 2).unwrap();
    l.stop(3).unwrap();
    l.close("stopped", 4).unwrap();
    // No host to seat helpers: refused, not run without them.
    let (_, make) = factory(100, agreeable());
    let on = cfg_with("owner");
    let err = note::prepare("tooled", "a", &env_in(&dir, &work, &on, make));
    assert!(err.err().unwrap().contains("cannot start helper children"));
    assert!(!dir.join("tooled-n2.jsonl").exists());
    // The ledger of a continuation starts with no approval at all.
    let st = state_of(&dir, "tooled");
    let next = DiscussionLog::at(&dir, "tooled-n2").unwrap();
    let k = tole_core::discussion::Continues {
        id: "tooled".into(),
        outcome: Gate::Report,
        summary: String::new(),
    };
    next.start_continuation(st.contract.unwrap(), k, vec!["a".into()], 5)
        .unwrap();
    let st = next.state().unwrap();
    assert_eq!(st.contract.as_ref().unwrap().tools, [SEARCH]);
    assert!(st.tool_grants().is_empty());
}

/// An id the owner typed that happens to look like a continuation is not one,
/// and a long id is still an id.
#[test]
fn the_id_of_a_continuation_steps_over_an_unrelated_discussion() {
    let (dir, cfg) = (tmp("note-ids"), config());
    let (_, make) = factory(100, agreeable());
    let e = env(&dir, &cfg, make);
    let long = "x".repeat(48);
    for id in ["pick-db", "pick-db-n2", &long] {
        let a = StartArgs {
            id: Some(id.into()),
            ..args(100_000)
        };
        start(&a, &e).unwrap();
    }
    assert_eq!(note::prepare("pick-db", "a", &e).unwrap().id, "pick-db-n3");
    let again = note::prepare("pick-db", "b", &e).err().unwrap();
    assert!(
        again.contains("already continued as `pick-db-n3`"),
        "{again}"
    );
    // `pick-db-n2` is a discussion of its own.
    let own = note::prepare("pick-db-n2", "a", &e).unwrap().id;
    assert_eq!(own, "pick-db-n2-n2");
    let cut = note::prepare(&long, "a", &e).unwrap().id;
    assert!(
        tole_core::discussion::id_ok(&cut) && cut.ends_with("-n2"),
        "{cut}"
    );
}
