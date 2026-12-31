//! #995: what a person refused binds the judge, whenever the deny comes, and only a sealed
//! log brings auto mode back when a session is opened again.

use super::*;
use tole_core::entry::{EntryType, NewEntry};
use tole_core::register::RegisterWrite;
use tole_core::state::{Pc, StateTransition};
use tole_core::storage::{Commit, JsonlStorage, Storage, UsageRecord};

fn is_repeat(o: &DecisionOutcome) -> bool {
    matches!(
        o,
        DecisionOutcome::Decided {
            transitioned: false,
            ..
        }
    )
}

/// A person's deny covers the call, not one entry: asked again, or waiting under an
/// older entry, it is a person's only (security review of #995, cases A and B). So
/// is every other edit of that file, which is how a refused edit would be reworded.
#[test]
fn a_call_a_person_denied_is_never_judged_again() {
    let r = Rig::new(mode());
    let input = edit("docs/a.md");
    let older = r.ask(&input);
    let reworded = r.ask(&edit_text("docs/a.md", "teh ", "the "));
    let elsewhere = r.ask(&edit("notes.txt"));
    let newer = r.ask(&input);
    r.queue.decide(&newer, false);
    let again = r.ask(&input);
    let mut other_hash = input.clone();
    other_hash["old_hash"] = json!("1");
    let alias = r.ask(&other_hash);
    let why = Some("denied_by_person");
    for id in [&older, &reworded, &again, &alias] {
        assert_eq!(r.never(id), why);
        assert_eq!(r.status(id), ApprovalStatus::Pending, "a person may decide");
        r.age(id, 601);
    }
    assert!(r.queue.claim_due().is_empty());
    assert_eq!(r.never(&elsewhere), None, "another file is not covered");
    // An allow refuses nothing, and another session is another task.
    r.queue.decide(&elsewhere, true);
    assert_eq!(r.never(&r.ask(&edit_text("notes.txt", "a", "b"))), None);
    let keys = denied::keys(None, Some("docs/a.md"));
    assert!(r.mode.is_refused("s1", &keys) && !r.mode.is_refused("s2", &keys));
    assert_eq!(keys, denied::keys(None, Some("Docs/A.md")));
}

/// The deny of a twin reaches a judge that is already at work and a grant that is
/// not spent yet.
#[test]
fn a_persons_deny_of_a_twin_stops_a_verdict_and_a_grant() {
    for granted in [false, true] {
        let r = Rig::new(mode());
        let input = edit("docs/a.md");
        let job = claimed(&r, &input);
        let twin = r.ask(&input);
        assert!(r.queue.claim_commit(&job.id));
        if granted {
            r.queue.finish_auto(&job.id, Ok(()));
        }
        r.queue.decide(&twin, false);
        if !granted {
            assert!(!r.queue.still_wanted(&job.id));
            assert_eq!(r.queue.finish_auto(&job.id, Ok(())), Finished::Lost);
            // The lost claim is gone: a person need not wait for it to run out.
            let done = r.queue.decide(&job.id, false);
            let first =
                |o: &_| matches!(o, DecisionOutcome::Decided { transitioned, .. } if *transitioned);
            assert!(first(&done), "{done:?}");
        }
        assert_eq!(r.decide(&input), Verdict::Deny, "granted: {granted}");
    }
}

/// A person's deny that comes after the judge, the expiry or their own allow does not
/// change the decision, but the call and its file are refused from then on.
#[test]
fn a_late_deny_refuses_what_follows() {
    let decided = |allow: bool, by: DecidedBy| {
        let r = Rig::new(mode());
        let input = edit("docs/a.md");
        let id = if by == DecidedBy::Human {
            let id = r.ask(&input);
            assert!(!is_repeat(&r.queue.decide(&id, true)));
            id
        } else if by == DecidedBy::Auto {
            let job = claimed(&r, &input);
            assert!(r.queue.claim_commit(&job.id));
            let verdict = allow.then_some(()).ok_or(AutoReason::Refused);
            assert_eq!(r.queue.finish_auto(&job.id, verdict), Finished::Applied);
            job.id
        } else {
            // The deny itself finds the entry past its expiry.
            let id = r.ask(&input);
            r.age(&id, 901);
            id
        };
        (r, id)
    };
    let cases = [
        (true, DecidedBy::Auto, ApprovalStatus::Approved),
        (false, DecidedBy::Auto, ApprovalStatus::Denied),
        (false, DecidedBy::Timeout, ApprovalStatus::Expired),
        (true, DecidedBy::Human, ApprovalStatus::Approved),
    ];
    for (allow, by, status) in cases {
        let (r, id) = decided(allow, by);
        let twin = r.ask(&edit_text("docs/a.md", "teh ", "the "));
        // A late allow refuses nothing.
        let marks = |o| match o {
            DecisionOutcome::Decided {
                transitioned: false,
                deny_marks,
                ..
            } => deny_marks.len(),
            other => panic!("{other:?}"),
        };
        assert_eq!(marks(r.queue.decide(&id, true)), 0, "{by:?}");
        assert_eq!(r.never(&twin), None, "{by:?}");
        assert_eq!(r.queue.one_shot.lock().unwrap().len(), usize::from(allow));
        // A deny does, and says what to record each time.
        for _ in 0..2 {
            assert_eq!(marks(r.queue.decide(&id, false)), 2, "{by:?}");
        }
        assert_eq!(r.status(&id), status, "the decision stands");
        assert_eq!(r.never(&twin), Some("denied_by_person"), "{by:?}");
        // Only the judge's grant is withdrawn.
        let left = r.queue.one_shot.lock().unwrap().len();
        assert_eq!(left, usize::from(by == DecidedBy::Human));
        let next = r.ask(&edit_text("docs/a.md", "teh t", "the t"));
        assert_eq!(r.never(&next), Some("denied_by_person"), "{by:?}");
        assert_eq!(r.never(&r.ask(&edit("notes.txt"))), None, "{by:?}");
    }
}

/// A refusal withdraws the judge's grants for that file in that session, nothing else.
#[test]
fn a_refusal_leaves_other_grants_alone() {
    let r = Rig::new(mode());
    let grant = |input: &Value| {
        let job = claimed(&r, input);
        assert!(r.queue.claim_commit(&job.id));
        r.queue.finish_auto(&job.id, Ok(()));
    };
    grant(&edit("docs/a.md"));
    grant(&edit("notes.txt"));
    let person = r.ask(&edit_text("docs/a.md", "teh ", "the "));
    r.queue.decide(&person, true);
    let refused = denied::keys(None, Some("docs/a.md"));
    let left = || r.queue.one_shot.lock().unwrap().len();
    r.queue.note_refusal(&mut [], "s2", &refused);
    assert_eq!(left(), 3, "another session");
    r.queue.note_refusal(&mut [], "s1", &refused);
    assert_eq!(left(), 2, "the grant for the file is gone");
    assert_eq!(r.decide(&edit("notes.txt")), Verdict::Allow);
    let by_person = r.decide(&edit_text("docs/a.md", "teh ", "the "));
    assert_eq!(by_person, Verdict::Allow);
}

/// A refusal can be given for an hour after an entry left the queue's own window, and
/// not after that; without auto mode the entry is gone with the window, as before.
#[test]
fn a_decided_entry_can_be_refused_for_an_hour() {
    let r = Rig::new(mode());
    let id = r.ask(&edit("docs/a.md"));
    r.age(&id, 901);
    r.queue.expire_due();
    r.age(&id, 2000);
    assert!(is_repeat(&r.queue.decide(&id, false)));
    r.queue.entries.lock().unwrap()[0]
        .auto
        .as_mut()
        .unwrap()
        .decided = Some(Instant::now() - RETENTION);
    let gone = r.queue.decide(&id, false);
    assert!(matches!(gone, DecisionOutcome::Unknown), "{gone:?}");

    let q = ApprovalQueue::shared();
    let id = q.queue_entry("s1", "edit_file", "d", 1, PathBuf::from("/x"));
    q.entries.lock().unwrap()[0].created_at_ms -= 901_000;
    assert!(matches!(q.decide(&id, false), DecisionOutcome::Unknown));
}

/// A mode that tracks session `s1`, and its log.
fn tracked(dir: &TestDir) -> (Arc<AutoMode>, JsonlStorage) {
    let mode = mode();
    mode.track("s1", &dir.join("s1.jsonl"), true);
    (mode, JsonlStorage::create(dir.path(), "s1", None).unwrap())
}

fn go(log: &mut JsonlStorage, pc: Pc) {
    let t = StateTransition::from(log.state().seq, pc);
    log.commit(Commit::new().transition(t)).unwrap();
}

/// Only the last record of a log proves anything, whatever comes after it: a word of a
/// turn, a step's usage row, a decision, a change of state.
#[test]
fn a_seal_holds_only_as_the_last_word_and_for_its_own_session() {
    let entry = NewEntry::root(EntryType::new(EntryType::MESSAGE), json!({"role": "user"}));
    let usage = UsageRecord {
        id: String::new(),
        entry_id: "e_1".into(),
        usage: json!({"prompt_tokens": 1}),
        cost_usd: None,
    };
    let decision = RegisterWrite::set("fact", "approval_apr-1", json!({"decision": "deny"}));
    let later = [
        Commit::new().entry(entry),
        Commit::new().usage(usage),
        Commit::new().register(decision),
        Commit::new().transition(StateTransition::from(0, Pc::Planning)),
    ];
    for mut after in later {
        let dir = TestDir::new("tole-approval-auto-seal");
        let (mode, mut log) = tracked(&dir);
        assert!(!sealed("s1", &log), "nothing is proven without a seal");
        assert!(mode.seal("s1", &mut log).unwrap());
        drop(log);
        let mut log = JsonlStorage::open(dir.join("s1.jsonl")).unwrap();
        assert!(sealed("s1", &log));
        assert!(!sealed("s1-copy", &log), "a renamed or copied log");
        let seq = log.state().seq;
        after.transition = after
            .transition
            .map(|t| StateTransition::from(seq, t.new_pc));
        log.commit(after).unwrap();
        assert!(!sealed("s1", &log));
        // At rest again, and still tracked: the end of this process seals it anew.
        if log.state().pc == Pc::Idle {
            assert!(mode.seal("s1", &mut log).unwrap() && sealed("s1", &log));
        }
    }
}

/// No seal while a deny is not in the log, for a session that ever ran without auto
/// mode, or in the middle of a turn, one that is parked at an approval included.
#[test]
fn a_session_that_owes_a_deny_is_not_sealed() {
    let dir = TestDir::new("tole-approval-auto-owed");
    let (r, mut log) = (Rig::new(mode()), tracked(&dir).1);
    let end = log.last_seq();
    let refused = |r: &Rig, log: &mut JsonlStorage| !r.mode.seal("s1", log).unwrap();
    assert!(refused(&r, &mut log), "not tracked");
    r.mode.track("s1", &dir.join("s1.jsonl"), true);
    let id = r.ask(&edit("docs/a.md"));
    let DecisionOutcome::Decided { deny_marks, .. } = r.queue.decide(&id, false) else {
        panic!("decided");
    };
    assert!(refused(&r, &mut log), "a deny that nothing recorded");
    r.mode.recorded("s2", &deny_marks);
    r.mode.recorded("s1", &deny_marks[..1]);
    assert!(refused(&r, &mut log), "nor all of it, nor for this session");
    r.mode.recorded("s1", &deny_marks);
    go(&mut log, Pc::Planning);
    assert!(refused(&r, &mut log), "its turn is not over");
    go(&mut log, Pc::Final);
    assert_eq!(log.last_seq(), end + 2, "a refused seal writes nothing");
    assert!(!refused(&r, &mut log));
    // A late deny owes its record like a first one.
    let late = r.ask(&edit("notes.txt"));
    r.queue.decide(&late, true);
    r.queue.decide(&late, false);
    assert!(refused(&r, &mut log));
    // Once without auto mode, never sealed.
    let s3 = dir.join("s3.jsonl");
    r.mode.track("s3", &s3, true);
    r.mode.track("s3", &s3, false);
    assert!(!r.mode.seal("s3", &mut log).unwrap());
}

/// The marks of a log are taken over under the id the session is opened with, and are
/// not owed to it.
#[test]
fn recalled_marks_bind_and_are_not_owed() {
    let dir = TestDir::new("tole-approval-auto-recall");
    let (mode, mut log) = tracked(&dir);
    let keys = denied::keys(None, Some("docs/a.md"));
    let marks = denial_writes(&keys, "apr-1");
    log.commit(marks.fold(Commit::new(), |c, w| c.register(w)))
        .unwrap();
    mode.recall("s1", &log);
    assert!(mode.is_refused("s1", &keys));
    assert!(mode.seal("s1", &mut log).unwrap());
}

/// One id can name two logs (a copied workspace), and everything that is kept by the id
/// would vouch for the wrong one: neither is sealed, in whatever order they are opened.
#[test]
fn an_id_with_two_logs_is_never_sealed() {
    let dir = TestDir::new("tole-approval-auto-two-logs");
    let mut log = JsonlStorage::create(dir.path(), "s1", None).unwrap();
    let (a, b) = (dir.join("a/s1.jsonl"), dir.join("b/s1.jsonl"));
    for (first, then) in [(false, true), (true, false), (true, true)] {
        let mode = mode();
        mode.track("s1", &b, first);
        assert_eq!(mode.seal("s1", &mut log).unwrap(), first);
        mode.track("s1", &a, then);
        assert!(!mode.seal("s1", &mut log).unwrap());
        for again in [&a, &a, &b] {
            mode.track("s1", again, true);
            assert!(!mode.seal("s1", &mut log).unwrap(), "for good");
        }
    }
    // The same log opened again (evicted meanwhile) is one log.
    let mode = mode();
    mode.track("s1", &a, true);
    mode.track("s1", &a, true);
    assert!(mode.seal("s1", &mut log).unwrap());
}

/// In a session without a judge (cron, a mission, no opt-in) a deny has nothing to mark,
/// neither the first nor a late one.
#[test]
fn a_deny_in_an_unattended_scope_leaves_no_marks() {
    let r = Rig::new(mode());
    let ask = || {
        let input = edit("docs/a.md");
        let req = request(r.dir.path(), "edit_file", &input);
        let call = (1, "digest".to_string());
        r.queue
            .queue_call("cron", &req, call, r.dir.join("cron.jsonl"))
    };
    let marks = |id: &str| match r.queue.decide(id, false) {
        DecisionOutcome::Decided { deny_marks, .. } => deny_marks,
        other => panic!("{other:?}"),
    };
    assert!(marks(&ask()).is_empty());
    let id = ask();
    assert_eq!(r.never(&id), Some("unattended_scope"));
    r.queue.decide(&id, true);
    assert!(marks(&id).is_empty());
}
