//! #995: what happens while the worker waits for the session's log, which a running
//! turn can hold for minutes, or while the log itself is slow.

use super::*;
use tole_core::state::MachineState;
use tole_core::storage::{Commit, StorageError, UsageRecord};

/// A log that runs `hook` after it wrote an automatic allow, before the worker can
/// settle the entry: a stalled disk with somebody acting meanwhile.
pub(super) struct Slow<'a> {
    pub log: &'a mut JsonlStorage,
    pub hook: &'a (dyn Fn() + Send + Sync),
}

impl Storage for Slow<'_> {
    fn session_id(&self) -> &str {
        self.log.session_id()
    }
    fn state(&self) -> MachineState {
        self.log.state()
    }
    fn last_seq(&self) -> u64 {
        self.log.last_seq()
    }
    fn entries(&self) -> &[Entry] {
        self.log.entries()
    }
    fn entry(&self, id: &str) -> Option<&Entry> {
        self.log.entry(id)
    }
    fn children(&self, id: &str) -> Vec<&Entry> {
        self.log.children(id)
    }
    fn get_register(&self, ns: &str, key: &str) -> Option<&Value> {
        self.log.get_register(ns, key)
    }
    fn list_register(&self, ns: &str) -> Vec<(&str, &Value)> {
        self.log.list_register(ns)
    }
    fn usages(&self) -> &[UsageRecord] {
        self.log.usages()
    }
    fn commit(&mut self, c: Commit) -> Result<Vec<Entry>, StorageError> {
        let allow = |v: &Value| v["decision"] == "allow";
        let verdict = c
            .registers
            .iter()
            .filter_map(|w| w.value.as_ref())
            .any(allow);
        let done = self.log.commit(c);
        if verdict {
            (self.hook)();
        }
        done
    }
    fn compact(&mut self) -> Result<(), StorageError> {
        self.log.compact()
    }
}

/// The verdict is in, and a turn holds the log: nothing is claimed while the worker
/// waits, so a person's deny is taken at once and is the only decision on record.
#[test]
fn a_person_can_deny_while_the_verdict_waits_for_the_log() {
    let r = Rig::new(mode());
    let input = edit("docs/a.md");
    let job = claimed(&r, &input);
    let held = Arc::new(std::sync::Barrier::new(2));
    let answered = Arc::clone(&held);
    let h = host(&r, move |t| {
        answered.wait(); // the judge is at work, the log is free
        answered.wait(); // the log is held
        allow(t)
    });
    std::thread::scope(|s| {
        let worker = s.spawn(|| run_job(&r.queue, &h, &job, &GO));
        held.wait();
        let turn = h.log.lock().unwrap();
        held.wait();
        let waits = || h.uses.load(Ordering::SeqCst) == 2;
        crate::test_dir::wait_until(Duration::from_secs(20), "the worker at the log", waits);
        std::thread::sleep(Duration::from_millis(50));
        let done = r.queue.decide(&job.id, false);
        assert!(
            matches!(
                done,
                DecisionOutcome::Decided {
                    transitioned: true,
                    ..
                }
            ),
            "{done:?}"
        );
        drop(turn);
        worker.join().unwrap();
    });
    assert_eq!(r.status(&job.id), ApprovalStatus::Denied);
    let key = format!("approval_{}", job.id);
    assert!(h.fact(&key).is_none(), "{:?}", h.fact(&key));
    assert!(h.fact(&format!("{key}_outcome")).is_none());
    assert_eq!(h.resumed(), 0);
    assert_eq!(h.log.lock().unwrap().usages().len(), 1, "tokens counted");
    assert_eq!(r.decide(&input), Verdict::Deny);
}

/// The switch goes off between the record and the transition: the log does not keep
/// an allow that never was one.
#[test]
fn a_recorded_allow_that_took_no_effect_is_taken_back_in_the_log() {
    let r = Rig::new(mode());
    let job = claimed(&r, &edit("docs/a.md"));
    let mut h = host(&r, allow);
    let queue = Arc::clone(&r.queue);
    h.slow = Some(Box::new(move || {
        queue.switch_auto_off();
    }));
    run_job(&r.queue, &h, &job, &GO);
    let key = format!("approval_{}", job.id);
    assert_eq!(h.fact(&key).unwrap()["decision"], "none");
    assert_eq!(
        h.fact(&format!("{key}_outcome")).unwrap()["outcome"],
        "lost"
    );
    assert_eq!(
        r.status(&job.id),
        ApprovalStatus::Pending,
        "a person decides"
    );
    assert_eq!(h.resumed(), 0);
}

/// Reaching the judge can take as long as a turn: the edit is not sent when a person
/// answered or the switch went off meanwhile.
#[test]
fn nothing_is_sent_to_the_judge_after_an_answer_or_the_switch() {
    for case in ["deny", "allow", "switch", "twin"] {
        let r = Rig::new(mode());
        let input = edit("docs/a.md");
        let job = claimed(&r, &input);
        let twin = r.ask(&input);
        let sent = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&sent);
        let mut h = host(&r, move |t| {
            counter.fetch_add(1, Ordering::SeqCst);
            allow(t)
        });
        let (queue, id) = (Arc::clone(&r.queue), job.id.clone());
        h.before_judge = Some(Box::new(move || match case {
            "switch" => drop(queue.switch_auto_off()),
            "twin" => drop(queue.decide(&twin, false)),
            word => drop(queue.decide(&id, word == "allow")),
        }));
        run_job(&r.queue, &h, &job, &GO);
        assert_eq!(sent.load(Ordering::SeqCst), 0, "{case}");
        assert_eq!(h.resumed(), 0, "{case}");
        assert!(h.fact(&format!("approval_{}", job.id)).is_none(), "{case}");
    }
}

/// A value of the edit became a known secret while the call waited: it is not sent.
#[test]
fn an_edit_that_turned_out_to_hold_a_secret_is_not_sent() {
    let r = Rig::new(mode());
    let word = "plain-words-of-995";
    let job = claimed(&r, &edit_text("docs/a.md", "teh", word));
    let sent = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&sent);
    let mut h = host(&r, move |t| {
        counter.fetch_add(1, Ordering::SeqCst);
        allow(t)
    });
    h.before_judge = Some(Box::new(move || {
        tole_core::secrets::add_role_secret("ROLE_995", word)
    }));
    run_job(&r.queue, &h, &job, &GO);
    assert_eq!(sent.load(Ordering::SeqCst), 0);
    assert_eq!(r.status(&job.id), ApprovalStatus::Pending);
    assert_eq!(r.never(&job.id), Some("secret_shape"));
}

/// The server begins to stop while the judge says allow: the answer counts for
/// nothing, whichever check sees it first.
#[test]
fn an_allow_that_arrives_in_a_shutdown_ends_denied() {
    let r = Rig::new(mode());
    let job = claimed(&r, &edit("docs/a.md"));
    let stop = Arc::new(AtomicBool::new(false));
    let mut h = host(&r, allow);
    let ends = Arc::clone(&stop);
    // At the second use of the log: the judge has answered.
    h.before_log = Some(Box::new(move |n| ends.store(n == 1, Ordering::SeqCst)));
    run_job(&r.queue, &h, &job, &stop);
    assert_eq!(r.status(&job.id), ApprovalStatus::Denied);
    let v = h.fact(&format!("approval_{}", job.id)).unwrap();
    assert_eq!(
        (&v["decision"], &v["reasonCode"]),
        (&json!("deny"), &json!("shutdown"))
    );
    assert_eq!(v["verdict"], "allow", "the judge did answer");
    assert_eq!(h.resumed(), 0);
}
