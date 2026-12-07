//! The care of a served session (#1378): a total order by strictness, a level a
//! session can only move up, an approver that stops applying the owner's allow
//! list when the level is above `configured`, and a record in the log that a
//! resumed session reads as a floor. Destructive stays outside all of it.

use serde_json::{json, Value};
use std::sync::Arc;
use tole_cli::approvals::care::{self, Care, CareHandle};
use tole_cli::approvals::{ApprovalQueue, QueueApprover};
use tole_core::approval::{AllowlistApprover, Approver, ToolRequest, Verdict};
use tole_core::storage::{Commit, JsonlStorage, Storage};
use tole_core::tool::{Risk, Tool, ToolRegistry};

mod common;
use common::TestDir;

fn req<'a>(tool: &'a str, risk: Risk, input: &'a Value) -> ToolRequest<'a> {
    ToolRequest {
        tool,
        risk,
        input,
        description: format!("{tool} description"),
        target: None,
        summary: None,
    }
}

fn approver(allow: &[&str], care: &CareHandle) -> (QueueApprover, Arc<ApprovalQueue>) {
    let queue = ApprovalQueue::shared();
    let a = QueueApprover::new(
        allow.iter().map(|s| s.to_string()).collect(),
        queue.clone(),
        "s-1",
        "/x".into(),
    )
    .with_care(care.clone());
    (a, queue)
}

#[test]
fn the_levels_are_ordered_by_strictness_and_the_words_are_exact() {
    assert!(Care::Configured < Care::AskFirst && Care::AskFirst < Care::LookOnly);
    for (i, a) in Care::ALL.iter().enumerate() {
        for (j, b) in Care::ALL.iter().enumerate() {
            assert_eq!(a.cmp(b), i.cmp(&j));
        }
        assert_eq!(Care::parse(a.as_str()), Some(*a));
    }
    for bad in [
        "",
        " ask_first",
        "ask_first ",
        "ASK_FIRST",
        "Ask_First",
        "ask-first",
        "askfirst",
        "just_do_it",
        "\0",
        "configured\n",
        "look only",
        "everything",
    ] {
        assert_eq!(Care::parse(bad), None, "{bad:?}");
    }
}

/// Every sequence of up to six requests over the whole order, from every start:
/// the effective level never drops, a looser request is refused and changes
/// nothing, and the level ends at the strictest one asked for.
#[test]
fn no_sequence_of_requests_ever_lowers_the_level() {
    fn walk(handle: &CareHandle, depth: usize, asked: Care) {
        if depth == 0 {
            return;
        }
        for want in Care::ALL {
            let before = handle.get();
            let branch = CareHandle::new(before);
            let result = branch.narrow(want);
            let after = branch.get();
            assert!(after >= before, "{before:?} then {want:?} gave {after:?}");
            match want.cmp(&before) {
                std::cmp::Ordering::Less => {
                    assert_eq!(result, Err(before), "{before:?} <- {want:?}");
                    assert_eq!(after, before, "a looser request changed the level");
                }
                std::cmp::Ordering::Equal => assert_eq!(result, Ok(false)),
                std::cmp::Ordering::Greater => {
                    assert_eq!(result, Ok(true));
                    assert_eq!(after, want);
                }
            }
            assert_eq!(after, asked.max(want).max(before));
            walk(&branch, depth - 1, asked.max(want));
        }
    }
    for start in Care::ALL {
        walk(&CareHandle::new(start), 6, start);
    }
}

#[test]
fn racing_requests_end_at_the_strictest_and_never_pass_through_a_lower_level() {
    for _ in 0..50 {
        let handle = CareHandle::new(Care::Configured);
        let seen_low = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let threads: Vec<_> = [
            Care::Configured,
            Care::AskFirst,
            Care::LookOnly,
            Care::AskFirst,
        ]
        .into_iter()
        .map(|want| {
            let (h, low) = (handle.clone(), seen_low.clone());
            std::thread::spawn(move || {
                let mut last = Care::Configured;
                for _ in 0..200 {
                    let _ = h.narrow(want);
                    let now = h.get();
                    if now < last {
                        low.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    last = now;
                }
            })
        })
        .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(handle.get(), Care::LookOnly);
        assert!(!seen_low.load(std::sync::atomic::Ordering::SeqCst));
    }
}

/// The baseline is what the owner's allow list gives: at `configured` an
/// allowlisted write runs unasked and anything else asks, as before this change.
#[test]
fn the_configured_level_is_the_owners_allow_list_unchanged() {
    let handle = CareHandle::default();
    assert_eq!(handle.get(), Care::Configured);
    let (a, queue) = approver(&["write_file"], &handle);
    let input = json!({"path": "a.txt"});
    assert_eq!(
        a.decide(&req("write_file", Risk::Write, &input)),
        Verdict::Allow
    );
    assert!(
        queue.list(None).is_empty(),
        "an allowlisted call asks nobody"
    );
    assert_eq!(
        a.decide(&req("edit_file", Risk::Write, &input)),
        Verdict::Deny
    );
    assert_eq!(
        queue.list(None).len(),
        1,
        "a call outside the list is queued"
    );
}

/// Above `configured` the allow list is not applied: the call that ran unasked
/// now asks. Nothing that asked before runs unasked, and a read still runs.
#[test]
fn ask_first_asks_for_what_the_allow_list_let_through_and_allows_nothing_new() {
    let handle = CareHandle::default();
    let (a, queue) = approver(&["write_file", "edit_*"], &handle);
    let input = json!({"path": "a.txt"});
    let tools = [
        ("write_file", Risk::Write),
        ("edit_file", Risk::Write),
        ("other", Risk::Write),
    ];
    let configured: Vec<Verdict> = tools
        .iter()
        .map(|(t, r)| a.decide(&req(t, *r, &input)))
        .collect();
    assert_eq!(configured, [Verdict::Allow, Verdict::Allow, Verdict::Deny]);
    assert_eq!(handle.narrow(Care::AskFirst), Ok(true));
    let strict: Vec<Verdict> = tools
        .iter()
        .map(|(t, r)| a.decide(&req(t, *r, &input)))
        .collect();
    assert_eq!(strict, [Verdict::Deny; 3]);
    // Everything that was allowed is a subset of what was allowed before.
    for (s, c) in strict.iter().zip(&configured) {
        assert!(*s == Verdict::Deny || *c == Verdict::Allow);
    }
    // One queue entry per write that ran unasked before, and the one that asked before.
    assert_eq!(queue.list(None).len(), 1 + 3);
    assert_eq!(
        a.decide(&req("read_file", Risk::ReadOnly, &input)),
        Verdict::Allow
    );
}

/// A recorded owner decision still lets its one call through at every level:
/// care narrows the standing list, it does not take an answer back.
#[test]
fn an_owner_decision_for_one_call_still_counts_at_every_level() {
    for level in [Care::Configured, Care::AskFirst, Care::LookOnly] {
        let handle = CareHandle::new(level);
        let (a, queue) = approver(&[], &handle);
        let input = json!({"path": "a.txt"});
        assert_eq!(
            a.decide(&req("write_file", Risk::Write, &input)),
            Verdict::Deny
        );
        let id = queue.list(None)[0].id.clone();
        queue.decide(&id, true);
        assert_eq!(
            a.decide(&req("write_file", Risk::Write, &input)),
            Verdict::Allow,
            "{level:?}"
        );
        assert_eq!(
            a.decide(&req("write_file", Risk::Write, &input)),
            Verdict::Deny,
            "once only"
        );
    }
}

/// Destructive is never allowlisted and never auto-allowed, at any level: the
/// three layers (registry, `AllowlistApprover`, the host approver) are the ones
/// of before, and the care handle reaches none of them.
#[test]
fn destructive_asks_at_every_level_and_is_still_never_allowlistable() {
    struct Gone;
    impl Tool for Gone {
        fn name(&self) -> &str {
            "delete_everything"
        }
        fn risk(&self) -> Risk {
            Risk::Destructive
        }
        fn execute(&self, _input: Value) -> Result<Value, String> {
            Ok(Value::Null)
        }
    }
    let input = json!({});
    for level in Care::ALL {
        let handle = CareHandle::new(level);
        // Layer 3, the host approver: a pattern that names it, or a lone `*`, allows nothing.
        let (a, _) = approver(&["delete_everything", "*"], &handle);
        assert_eq!(
            a.decide(&req("delete_everything", Risk::Destructive, &input)),
            Verdict::Deny,
            "{level:?}"
        );
        // Layer 1, the registry: a non-interactive approver cannot host a Destructive tool.
        let (a, _) = approver(&["*"], &handle);
        let mut reg = ToolRegistry::with_approver(a);
        let err = reg.register(Box::new(Gone)).unwrap_err();
        assert!(
            err.contains("non-interactive") && err.contains("never allowlistable"),
            "{err}"
        );
    }
    // Layer 2, the allowlist approver of tole-core, with every pattern shape.
    for pattern in ["delete_everything", "*", "delete_*"] {
        let a = AllowlistApprover::allow_only(vec![pattern.to_string()]);
        assert_eq!(
            a.decide(&req("delete_everything", Risk::Destructive, &input)),
            Verdict::Deny
        );
    }
}

fn scratch(tag: &str) -> (TestDir, JsonlStorage) {
    let dir = TestDir::new(&format!("tole-care-{tag}"));
    let s = JsonlStorage::create(&dir, "s", None).unwrap();
    (dir, s)
}

#[test]
fn a_log_without_the_record_replays_as_configured_and_the_record_is_a_floor() {
    let (dir, mut s) = scratch("floor");
    assert_eq!(
        care::recorded_floor(&s),
        Care::Configured,
        "an old log has no care entry"
    );
    s.commit(Commit::new().register(care::record_write(Care::AskFirst)))
        .unwrap();
    assert_eq!(care::recorded_floor(&s), Care::AskFirst);
    drop(s);
    // The line is a plain register entry: a reader that has never heard of
    // `fact/care` replays it as any other register.
    let text = std::fs::read_to_string(dir.join("s.jsonl")).unwrap();
    let line: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(line["kind"], "register", "{line}");
    assert_eq!(
        (line["namespace"].as_str(), line["key"].as_str()),
        (Some("fact"), Some("care"))
    );
    let reopened = JsonlStorage::open(dir.join("s.jsonl")).unwrap();
    assert_eq!(care::recorded_floor(&reopened), Care::AskFirst);
    // A resumed session starts from the baseline moved up to the floor, never below it.
    for (baseline, expect) in [
        (Care::Configured, Care::AskFirst),
        (Care::AskFirst, Care::AskFirst),
        (Care::LookOnly, Care::LookOnly),
    ] {
        let h = CareHandle::new(baseline);
        let _ = h.narrow(care::recorded_floor(&reopened));
        assert_eq!(h.get(), expect, "from {baseline:?}");
    }
}

/// A log that holds something else under `fact/care` (a hand edit) can only
/// make the session stricter: an unknown word, a wrong type and `look_only`
/// all read as `ask_first`, and a recorded `configured` is no loosening.
#[test]
fn a_tampered_record_can_only_tighten() {
    let (_dir, mut s) = scratch("tamper");
    let at_ms = 1;
    for (value, expect) in [
        (json!({"care": "everything", "atMs": at_ms}), Care::AskFirst),
        (json!({"care": 7}), Care::AskFirst),
        (json!({"care": null}), Care::AskFirst),
        (json!("ask_first"), Care::AskFirst),
        (json!({"care": "look_only"}), Care::AskFirst),
        (json!({}), Care::AskFirst),
        (json!({"care": "configured"}), Care::Configured),
    ] {
        let w = tole_core::register::RegisterWrite::set(
            care::REGISTER.0,
            care::REGISTER.1,
            value.clone(),
        );
        s.commit(Commit::new().register(w)).unwrap();
        assert_eq!(care::recorded_floor(&s), expect, "{value}");
        // Whatever it holds, the floor never takes a session below its baseline.
        let h = CareHandle::new(Care::AskFirst);
        let _ = h.narrow(care::recorded_floor(&s));
        assert!(h.get() >= Care::AskFirst);
    }
}
