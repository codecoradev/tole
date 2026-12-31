//! #995: one entry is settled exactly once whoever comes first, and only a session
//! with auto mode is ever judged.

pub(super) use super::policy_tests::{edit, edit_text, mode, mode_with, request, Folder};
use super::*;
use crate::approvals::{
    approval_json, ApprovalEvent, ApprovalQueue, ApprovalStatus, DecisionOutcome, QueueApprover,
};
use crate::test_dir::TestDir;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tole_core::approval::{Approver, Verdict};

type Seen = Arc<Mutex<Vec<(String, Option<DecidedBy>)>>>;

/// A workspace, a queue with its mode installed and the approver of session `s1`.
pub(super) struct Rig {
    at: Folder,
    pub queue: Arc<ApprovalQueue>,
}

impl std::ops::Deref for Rig {
    type Target = Folder;
    fn deref(&self) -> &Folder {
        &self.at
    }
}

impl Rig {
    pub fn new(mode: Arc<AutoMode>) -> Rig {
        let queue = ApprovalQueue::shared();
        queue.install_auto(Arc::clone(&mode));
        let at = Folder::new(mode);
        Rig { at, queue }
    }

    pub fn approver(&self, allow: &[&str]) -> QueueApprover {
        QueueApprover::new(
            allow.iter().map(|s| s.to_string()).collect(),
            Arc::clone(&self.queue),
            "s1",
            self.dir.join("s1.jsonl"),
        )
        .with_care(self.care.clone())
        .with_auto(Some(self.session()))
    }

    /// Queue `input` as an `edit_file` call and return its entry id.
    pub fn ask(&self, input: &Value) -> String {
        assert_eq!(self.decide(input), Verdict::Deny);
        self.queue.list(None).last().unwrap().id.clone()
    }

    pub fn decide(&self, input: &Value) -> Verdict {
        self.approver(&[])
            .decide(&request(self.dir.path(), "edit_file", input))
    }

    pub fn never(&self, id: &str) -> Option<&'static str> {
        let all = self.queue.list(None);
        let e = all.iter().find(|e| e.id == id).unwrap();
        e.auto.as_ref().unwrap().eligibility.never()
    }

    pub fn status(&self, id: &str) -> ApprovalStatus {
        let all = self.queue.list(None);
        all.iter().find(|e| e.id == id).unwrap().status
    }

    /// As if the entry had been queued `secs` earlier, on both clocks.
    pub fn age(&self, id: &str, secs: u64) {
        let mut list = self.queue.entries.lock().unwrap();
        let e = list.iter_mut().find(|e| e.id == id).unwrap();
        e.created_at_ms -= secs * 1000;
        let a = e.auto.as_mut().unwrap();
        a.due_at_ms -= secs * 1000;
        a.queued -= Duration::from_secs(secs);
    }

    pub fn events(&self) -> Seen {
        let seen = Seen::default();
        let sink = Arc::clone(&seen);
        self.queue.set_notifier(Some(Arc::new(move |e| {
            if let ApprovalEvent::Resolved { info, status } = e {
                let row = (status.as_str().to_string(), info.decided_by);
                sink.lock().unwrap().push(row);
            }
        })));
        seen
    }
}

#[test]
fn the_shipped_policy_never_asks_a_judge() {
    let r = Rig::new(mode_with(|p| p.classes = released().to_vec()));
    let id = r.ask(&edit("docs/a.md"));
    assert_eq!(r.never(&id), Some("class_not_released"));
    r.age(&id, 601);
    assert!(r.queue.claim_due().is_empty());
}

#[test]
fn a_rule_of_the_owner_and_a_tightened_care_keep_a_call_human() {
    let r = Rig::new(mode());
    let input = edit("docs/a.md");
    let req = request(r.dir.path(), "edit_file", &input);
    // A deny never reaches the queue at all.
    assert_eq!(r.approver(&["!edit_file"]).decide(&req), Verdict::Deny);
    assert!(r.queue.list(None).is_empty());
    let id = r.ask(&input);
    assert_eq!(r.never(&id), None);
    let ask_first = crate::approvals::care::Care::AskFirst;
    r.care.narrow(ask_first).unwrap();
    r.age(&id, 601);
    assert!(r.queue.claim_due().is_empty(), "tightened while it waited");
    assert_eq!(r.never(&id), Some("switched_off"));
    let id = r.ask(&edit("notes.txt"));
    assert_eq!(r.never(&id), Some("switched_off"));
}

/// A mission, a cron run and any session without auto mode use an approver
/// without it: never judged, even in a process that has it on.
#[test]
fn an_approver_without_auto_mode_is_never_judged() {
    let r = Rig::new(mode());
    let a = QueueApprover::new(vec![], Arc::clone(&r.queue), "m1", PathBuf::from("/x"));
    let input = edit("docs/a.md");
    a.decide(&request(r.dir.path(), "edit_file", &input));
    let id = r.queue.list(None)[0].id.clone();
    assert_eq!(r.never(&id), Some("unattended_scope"));
    r.age(&id, 601);
    assert!(r.queue.claim_due().is_empty());
    r.age(&id, 300);
    assert_eq!(r.queue.expire_due(), 1, "denied by the hard expiry");
}

/// A claimed entry of `r`, ready for its verdict.
pub(super) fn claimed(r: &Rig, input: &Value) -> JudgeJob {
    let id = r.ask(input);
    r.age(&id, 601);
    let mut jobs = r.queue.claim_due();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, id);
    jobs.remove(0)
}

#[cfg(test)]
#[path = "approval_auto_queue_tests.rs"]
mod queue_tests;

#[cfg(test)]
#[path = "approval_auto_denied_tests.rs"]
mod denied_tests;
