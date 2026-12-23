//! Who has heard an owner note (#1078): what the ledger can tell about the
//! call a contribution came from.

use crate::discussion_notes::{finish_round, go, log};
use tole_core::discussion::log::DiscussionLog;
use tole_core::discussion::Gate;

/// Which calls make a turn one that may not have heard the note. `who` is
/// always coder; ops is asked after the note.
#[test]
fn a_turn_is_unheard_when_any_call_it_may_come_from_is_older_than_the_note() {
    let what = "participant-coder";
    let heard = |tag: &str, before: &dyn Fn(&DiscussionLog), after: &dyn Fn(&DiscussionLog)| {
        let (l, _d) = log(tag, 100_000, Some(3));
        before(&l);
        l.note("consider the cost", 3).unwrap();
        after(&l);
        l.contribute(1, "coder", "sqlite", 5).unwrap();
        l.contribute(1, "ops", "sqlite", 5).unwrap();
        let unheard = l.state().unwrap().note_unheard(1);
        let gate = finish_round(&l, 1);
        assert_eq!(gate == Gate::Report, !unheard, "{tag}");
        !unheard
    };
    let ask = |l: &DiscussionLog| go(l.reserve(1, what, 100, 4).unwrap());
    let c2 = "c2"; // the first record after the contract

    // Two terminals: the old call's reply lands after a newer call of the same
    // participant was reserved.
    let first = |l: &DiscussionLog| assert_eq!(ask(l), c2);
    assert!(!heard("two", &first, &|l| {
        ask(l);
        l.settle(c2, 50, 4).unwrap();
    }));
    // The same with the reply already back when the note came.
    let done = |l: &DiscussionLog| l.settle(&ask(l), 50, 2).unwrap();
    assert!(!heard("back", &done, &|l| {
        ask(l);
    }));
    // The retry of a timed-out call sends its old text.
    let timed_out = |l: &DiscussionLog| {
        l.settle_charged(&ask(l), "timeout", 2).unwrap();
    };
    let retry = |l: &DiscussionLog| {
        let again = go(l.reserve_retry(1, what, 100, c2, 4).unwrap());
        l.settle(&again, 50, 4).unwrap();
    };
    assert!(!heard("retry-after", &timed_out, &retry));
    assert!(!heard("retry-across", &first, &|l| {
        l.settle_charged(c2, "timeout", 4).unwrap();
        retry(l);
    }));

    // An old call that gave no reply costs no round: it crashed, timed out or
    // failed before anything was sent, and the turn was asked for anew.
    let anew = |l: &DiscussionLog| l.settle(&ask(l), 50, 4).unwrap();
    assert!(heard("crashed", &first, &anew));
    assert!(heard("timed-out", &timed_out, &anew));
    let failed = |l: &DiscussionLog| l.settle_unsent(&ask(l), 2).unwrap();
    assert!(heard("failed", &failed, &anew));
    // Reserved before the note and given back, unsent, after it.
    assert!(heard("given-back", &first, &|l| {
        l.settle_unsent(c2, 4).unwrap();
        anew(l);
    }));
    // The mark is one optional word: other settles are written as before.
    let (l, d) = log("mark", 1_000, None);
    l.settle(&ask(&l), 0, 2).unwrap();
    l.settle_unsent(&ask(&l), 3).unwrap();
    let text = std::fs::read_to_string(d.join("pick-db.jsonl")).unwrap();
    let ends: Vec<&str> = text.lines().filter(|l| l.contains("settle")).collect();
    assert!(ends[0].ends_with(r#""event":"settle","call":"c2","tokens":0}"#));
    assert!(ends[1].ends_with(r#""tokens":0,"unsent":true}"#));
    // A reply that reported no tokens is a reply.
    let free = |l: &DiscussionLog| l.settle(&ask(l), 0, 2).unwrap();
    assert!(!heard("free", &free, &|_| {}));
    assert!(!heard("free-across", &first, &|l| {
        l.settle(c2, 0, 4).unwrap();
    }));
}

/// Two notes in one round: hearing the first is not hearing the second.
#[test]
fn the_newest_note_of_a_round_is_the_one_to_hear() {
    for asked_after_both in [false, true] {
        let (l, _d) = log("two-notes", 100_000, Some(3));
        l.note("first", 2).unwrap();
        let ask = |who: &str| {
            let c = go(l.reserve(1, &format!("participant-{who}"), 100, 3).unwrap());
            l.settle(&c, 50, 3).unwrap();
        };
        if !asked_after_both {
            ask("coder");
        }
        l.note("second", 4).unwrap();
        if asked_after_both {
            ask("coder");
        }
        l.contribute(1, "coder", "sqlite", 5).unwrap();
        ask("ops");
        l.contribute(1, "ops", "sqlite", 5).unwrap();
        assert_eq!(l.state().unwrap().note_unheard(1), !asked_after_both);
    }
}
