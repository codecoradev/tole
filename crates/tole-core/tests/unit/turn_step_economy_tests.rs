//! #1473: a plan update rides in the batch with the calls it accompanies.
//! Everything here goes through the public loop (`run_turn`, `resume_turn`).

use crate::approval::{AllowlistApprover, Approver, ToolRequest, Verdict};
use crate::entry::{Entry, EntryType, NewEntry};
use crate::machine::{begin, begin_batch_member, finish, settle_ok, ReplaySafety};
use crate::mock::MockProvider;
use crate::openai::{OpenAiConfig, OpenAiProvider};
use crate::provider::{Provider, ProviderError, ProviderOutput};
use crate::state::{Pc, StateTransition};
use crate::storage::{Commit, JsonlStorage, Storage};
use crate::test_dir::TestDir;
use crate::todo::{TodoReadTool, TodoState, TodoWriteTool};
use crate::tool::{Risk, Tool, ToolRegistry};
use crate::turn::{clamp_turn_steps, resume_turn, run_turn, TurnOutcome};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::Arc;

/// Mock tool per risk tier (`fail` makes `execute` return an error).
struct Fake(&'static str, Risk, bool);
impl Tool for Fake {
    fn name(&self) -> &str {
        self.0
    }
    fn risk(&self) -> Risk {
        self.1
    }
    fn execute(&self, _input: Value) -> Result<Value, String> {
        if self.2 {
            Err("stale hash".into())
        } else {
            Ok(json!({ "ok": self.0 }))
        }
    }
}

struct InteractiveAllow;
impl Approver for InteractiveAllow {
    fn decide(&self, _req: &ToolRequest<'_>) -> Verdict {
        Verdict::Allow
    }
    fn interactive(&self) -> bool {
        true
    }
}

/// Scripted responses: `(first call or final, the calls after it)`.
struct Scripted {
    script: VecDeque<(ProviderOutput, Vec<(String, Value)>)>,
    extras: Vec<(String, Value)>,
    calls: usize,
}
impl Scripted {
    fn new(script: Vec<(ProviderOutput, Vec<(String, Value)>)>) -> Self {
        Self {
            script: script.into(),
            extras: Vec::new(),
            calls: 0,
        }
    }
}
impl Provider for Scripted {
    fn complete(&mut self, _t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        self.calls += 1;
        let (out, extras) = self
            .script
            .pop_front()
            .ok_or_else(|| ProviderError("script exhausted".into()))?;
        self.extras = extras;
        Ok(out)
    }
    fn last_extra_tool_calls(&self) -> Vec<(String, Value)> {
        self.extras.clone()
    }
}

fn call(tool: &str, input: Value) -> ProviderOutput {
    ProviderOutput::ToolCall {
        tool: tool.into(),
        input,
    }
}
/// A valid input of `tool`: a one-task list for `todo_write`, `{}` otherwise.
fn any_input(tool: &str) -> Value {
    if tool == "todo_write" {
        todo_input(&[("x", "pending")])
    } else {
        json!({})
    }
}
fn extra(tool: &str, input: Value) -> (String, Value) {
    (tool.into(), input)
}
fn fin(text: &str) -> ProviderOutput {
    ProviderOutput::Final { text: text.into() }
}
fn todo_input(items: &[(&str, &str)]) -> Value {
    json!({ "todos": items.iter().map(|(c, s)| json!({ "content": c, "status": s })).collect::<Vec<_>>() })
}

/// `read_file` (ReadOnly), `edit_file` (Write) and `todo_write`: the real
/// tool when `companion` is set, a plain Write stand-in otherwise.
fn registry(allowed: &[&str], fail_edit: bool, companion: bool) -> (ToolRegistry, Arc<TodoState>) {
    let state = TodoState::new();
    let mut reg = ToolRegistry::with_approver(AllowlistApprover::allow_only(
        allowed.iter().map(|s| s.to_string()).collect(),
    ));
    reg.register(Box::new(Fake("read_file", Risk::ReadOnly, false)))
        .unwrap();
    reg.register(Box::new(Fake("edit_file", Risk::Write, fail_edit)))
        .unwrap();
    let todo: Box<dyn Tool> = if companion {
        Box::new(TodoWriteTool::new(Arc::clone(&state)))
    } else {
        Box::new(Fake("todo_write", Risk::Write, false))
    };
    reg.register(todo).unwrap();
    (reg, state)
}

fn todos_of(state: &Arc<TodoState>) -> Vec<Value> {
    TodoReadTool::new(Arc::clone(state))
        .execute(json!({}))
        .unwrap()["todos"]
        .as_array()
        .cloned()
        .unwrap()
}

fn kinds(s: &JsonlStorage, kind: &str) -> Vec<Entry> {
    s.entries()
        .iter()
        .filter(|e| e.kind.as_str() == kind)
        .cloned()
        .collect()
}

fn ran(s: &JsonlStorage) -> Vec<&str> {
    s.entries()
        .iter()
        .filter(|e| e.kind.as_str() == "intent")
        .filter_map(|e| e.payload["tool"].as_str())
        .collect()
}

/// Per intent of the turn: did it join the assistant message before it?
fn joined(s: &JsonlStorage) -> Vec<bool> {
    kinds(s, "intent")
        .iter()
        .map(|e| e.payload["batch"] == json!(true))
        .collect()
}

/// A session cut off between `begin` and the settlement of `pending`, after
/// an earlier call settled.
fn write_crashed_session(
    dir: &TestDir,
    id: &str,
    first: (&str, Value, ReplaySafety, Value),
    pending: (&str, Value, ReplaySafety, bool),
) {
    let mut s = JsonlStorage::create(dir, id, None).unwrap();
    let seq = s.state().seq;
    s.commit(
        Commit::new()
            .entry(NewEntry::root(
                EntryType::new(EntryType::MESSAGE),
                json!({ "role": "user", "text": "go" }),
            ))
            .transition(StateTransition::from(seq, Pc::Planning)),
    )
    .unwrap();
    let seq = s.state().seq;
    s.commit(Commit::new().transition(StateTransition::from(seq, Pc::ToolCall)))
        .unwrap();
    let h1 = begin(&mut s, first.0, first.1, first.2, None).unwrap();
    settle_ok(&mut s, &h1, first.3).unwrap();
    finish(&mut s).unwrap();
    let seq = s.state().seq;
    s.commit(Commit::new().transition(StateTransition::from(seq, Pc::ToolCall)))
        .unwrap();
    if pending.3 {
        begin_batch_member(&mut s, pending.0, pending.1, pending.2, None).unwrap();
    } else {
        begin(&mut s, pending.0, pending.1, pending.2, None).unwrap();
    }
}

/// Three plan updates, each sent in one response with the calls it goes with.
/// Under the first batch rule (#480, all-ReadOnly) such a response ran its
/// first call only and the model re-asked the rest: 7 provider requests for
/// this work. With the plan update riding along it takes 4.
#[test]
fn a_plan_update_riding_with_its_calls_takes_4_requests_instead_of_7() {
    let plan = todo_input(&[("inspect", "in_progress"), ("edit", "pending")]);
    let update = todo_input(&[("inspect", "completed"), ("edit", "in_progress")]);
    let done = todo_input(&[("inspect", "completed"), ("edit", "completed")]);
    let (a, b) = (json!({ "path": "a.rs" }), json!({ "path": "b.rs" }));
    let done_text = || fin("Done.\nMISSION_COMPLETE");

    // Control: a todo_write that is a plain Write keeps the first rule.
    let (reg, _) = registry(&["todo_write", "edit_file"], false, false);
    let dir = TestDir::new("tole-eco-first-rule");
    let mut s = JsonlStorage::create(&dir, "first", None).unwrap();
    let mut first_rule = Scripted::new(vec![
        (
            call("todo_write", plan.clone()),
            vec![extra("read_file", a.clone()), extra("read_file", b.clone())],
        ),
        (
            call("read_file", a.clone()),
            vec![extra("read_file", b.clone())],
        ),
        (
            call("todo_write", update.clone()),
            vec![extra("edit_file", a.clone())],
        ),
        (call("edit_file", a.clone()), vec![]),
        (
            call("read_file", a.clone()),
            vec![extra("todo_write", done.clone())],
        ),
        (call("todo_write", done.clone()), vec![]),
        (done_text(), vec![]),
    ]);
    let out = run_turn(&mut s, &mut first_rule, &reg, "ship the fix").unwrap();
    assert!(matches!(out, TurnOutcome::Final { .. }));
    assert_eq!(
        first_rule.calls, 7,
        "every call sent next to a plan update is re-asked"
    );
    // Only the all-ReadOnly response ran as a batch.
    assert_eq!(joined(&s), [false, false, true, false, false, false, false]);

    // The plan update rides in the batch with the calls it was sent with: three
    // such steps and a final fit a turn capped at four steps.
    let _cap = clamp_turn_steps(4);
    let (reg, todos) = registry(&["todo_write", "edit_file"], false, true);
    let dir = TestDir::new("tole-eco-riding");
    let mut s = JsonlStorage::create(&dir, "riding", None).unwrap();
    let mut riding = Scripted::new(vec![
        (
            call("todo_write", plan),
            vec![extra("read_file", a.clone()), extra("read_file", b)],
        ),
        (
            call("todo_write", update),
            vec![extra("edit_file", a.clone())],
        ),
        (call("read_file", a), vec![extra("todo_write", done)]),
        (done_text(), vec![]),
    ]);
    let out = run_turn(&mut s, &mut riding, &reg, "ship the fix").unwrap();
    assert!(matches!(out, TurnOutcome::Final { wrote: true, .. }));
    assert_eq!(riding.calls, 4, "three plan updates and a final");

    // The same calls ran, in model order, and every one settled.
    assert_eq!(
        ran(&s),
        [
            "todo_write",
            "read_file",
            "read_file",
            "todo_write",
            "edit_file",
            "read_file",
            "todo_write"
        ]
    );
    let intents = kinds(&s, "intent");
    assert_eq!(joined(&s), [false, true, true, false, true, false, true]);
    let guarded: Vec<bool> = intents
        .iter()
        .map(|e| e.payload["replay"] == "guarded")
        .collect();
    assert_eq!(guarded, [true, false, false, true, true, false, true]);
    assert_eq!(kinds(&s, "tool_result").len(), 7);
    assert_eq!(todos_of(&todos)[1]["status"], json!("completed"));

    // On the wire each step is one assistant message with its calls, then a
    // result per call: the shape of a read-only batch.
    let wire =
        OpenAiProvider::new(OpenAiConfig::new("https://x/v1", "m", "k")).request_body(s.entries());
    let msgs = wire["messages"].as_array().unwrap();
    let per_step: Vec<usize> = msgs
        .iter()
        .filter_map(|m| m["tool_calls"].as_array().map(Vec::len))
        .collect();
    assert_eq!(per_step, [3, 2, 2]);
    assert_eq!(
        msgs.iter().filter(|m| m["role"] == json!("tool")).count(),
        7
    );
}

/// A response runs in full with exactly one companion and at most one other
/// Write call; without a companion the first rule still decides.
#[test]
fn a_response_runs_in_full_with_one_companion_and_at_most_one_other_write() {
    let (reg, _) = registry(&["todo_write", "edit_file"], false, true);
    for (i, (first, rest, runs)) in [
        ("todo_write", vec!["read_file", "read_file"], true),
        ("read_file", vec!["todo_write"], true),
        ("edit_file", vec!["todo_write"], true),
        ("todo_write", vec!["edit_file", "read_file"], true),
        ("read_file", vec!["edit_file"], false),
        ("todo_write", vec!["edit_file", "edit_file"], false),
        ("todo_write", vec!["todo_write"], false),
        ("todo_write", vec!["nope"], false),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = TestDir::new(&format!("tole-eco-scope-{i}"));
        let mut s = JsonlStorage::create(&dir, "scope", None).unwrap();
        let extras: Vec<_> = rest.iter().map(|t| extra(t, any_input(t))).collect();
        let mut p = Scripted::new(vec![
            (call(first, any_input(first)), extras),
            (fin("ok"), vec![]),
        ]);
        let out = run_turn(&mut s, &mut p, &reg, "go").unwrap();
        assert!(
            matches!(out, TurnOutcome::Final { .. }),
            "{first} + {rest:?}: {out:?}"
        );
        let full = 1 + rest.len();
        assert_eq!(
            kinds(&s, "intent").len(),
            if runs { full } else { 1 },
            "{first} + {rest:?}"
        );
    }
    // Nothing Destructive rides in one, whoever approves it.
    let mut lenient = ToolRegistry::with_approver(InteractiveAllow);
    lenient
        .register(Box::new(Fake("delete_file", Risk::Destructive, false)))
        .unwrap();
    lenient
        .register(Box::new(TodoWriteTool::new(TodoState::new())))
        .unwrap();
    let dir = TestDir::new("tole-eco-scope-destructive");
    let mut s = JsonlStorage::create(&dir, "scope", None).unwrap();
    let mut p = Scripted::new(vec![
        (
            call("todo_write", todo_input(&[("x", "pending")])),
            vec![extra("delete_file", json!({ "path": "x" }))],
        ),
        (fin("ok"), vec![]),
    ]);
    let out = run_turn(&mut s, &mut p, &lenient, "go").unwrap();
    assert!(matches!(out, TurnOutcome::Final { .. }));
    assert_eq!(ran(&s), ["todo_write"], "delete_file is re-asked, not run");
}

#[test]
fn a_companion_batch_keeps_the_gate_and_the_stubs() {
    // The gate still decides every call: a denied plan update ends the batch
    // after the read before it, and leaves no intent of its own.
    let (reg, todos) = registry(&["edit_file"], false, true);
    let dir = TestDir::new("tole-eco-denied");
    let mut s = JsonlStorage::create(&dir, "denied", None).unwrap();
    let mut p = Scripted::new(vec![(
        call("read_file", json!({ "path": "a.rs" })),
        vec![extra("todo_write", todo_input(&[("x", "in_progress")]))],
    )]);
    let out = run_turn(&mut s, &mut p, &reg, "go").unwrap();
    assert!(matches!(
        out,
        TurnOutcome::ApprovalRequired { ref name } if name == "todo_write"
    ));
    assert_eq!(ran(&s), ["read_file"]);
    assert!(todos_of(&todos).is_empty());

    // A failed call stubs what follows it, and each stub records its contract:
    // `idempotent` for a read, `never` for a plan update.
    let (reg, todos) = registry(&["todo_write", "edit_file"], true, true);
    let dir = TestDir::new("tole-eco-stub");
    let mut s = JsonlStorage::create(&dir, "stub", None).unwrap();
    let mut p = Scripted::new(vec![
        (
            call("edit_file", json!({})),
            vec![
                extra("read_file", json!({})),
                extra("todo_write", todo_input(&[("edit", "completed")])),
            ],
        ),
        (fin("saw the failure"), vec![]),
    ]);
    assert!(matches!(
        run_turn(&mut s, &mut p, &reg, "go").unwrap(),
        TurnOutcome::Final { .. }
    ));
    let intents = kinds(&s, "intent");
    assert_eq!(intents.len(), 3, "the failed call and both stubs");
    assert_eq!(intents[1].payload["replay"], "idempotent");
    assert_eq!(intents[2].payload["replay"], "never");
    assert_eq!(kinds(&s, "error").len(), 3);
    assert!(
        todos_of(&todos).is_empty(),
        "plan not marked done on failure"
    );
}

#[test]
fn a_log_from_before_the_change_and_a_cut_off_companion_batch_resume() {
    let read_arg = json!({ "path": "a.rs" });
    let todo_a = todo_input(&[("a", "in_progress")]);
    let todo_done = todo_input(&[("a", "completed")]);

    // 1. A log from before #1473: a plan update on its own, then a pending read.
    let dir = TestDir::new("tole-eco-resume-before");
    write_crashed_session(
        &dir,
        "before",
        (
            "todo_write",
            todo_a,
            ReplaySafety::Guarded,
            json!([{ "content": "a", "status": "in_progress" }]),
        ),
        (
            "read_file",
            read_arg.clone(),
            ReplaySafety::Idempotent,
            false,
        ),
    );
    let mut reopened = JsonlStorage::open(dir.join("before.jsonl")).unwrap();
    let (reg, _) = registry(&["todo_write"], false, true);
    let mut p = MockProvider::scripted(vec![fin("recovered")]);
    assert!(matches!(
        resume_turn(&mut reopened, &mut p, &reg).unwrap(),
        TurnOutcome::Final { .. }
    ));
    assert_eq!(kinds(&reopened, "tool_result").len(), 2);

    // 2. A cut-off plan update that rode in a batch asks the gate again.
    for allow_todo in [true, false] {
        let dir = TestDir::new(&format!("tole-eco-resume-batch-{allow_todo}"));
        write_crashed_session(
            &dir,
            "batch",
            (
                "read_file",
                read_arg.clone(),
                ReplaySafety::Idempotent,
                json!({ "ok": "read_file" }),
            ),
            ("todo_write", todo_done.clone(), ReplaySafety::Guarded, true),
        );
        let mut reopened = JsonlStorage::open(dir.join("batch.jsonl")).unwrap();
        let allowed: &[&str] = if allow_todo { &["todo_write"] } else { &[] };
        let (reg, todos) = registry(allowed, false, true);
        let mut p = MockProvider::scripted(vec![fin("after the crash")]);
        let out = resume_turn(&mut reopened, &mut p, &reg).unwrap();
        if allow_todo {
            assert!(matches!(out, TurnOutcome::Final { wrote: true, .. }));
            assert_eq!(kinds(&reopened, "tool_result").len(), 2);
            assert_eq!(todos_of(&todos).len(), 1);
            let wire = OpenAiProvider::new(OpenAiConfig::new("https://x/v1", "m", "k"))
                .request_body(reopened.entries());
            assert_eq!(
                wire["messages"][1]["tool_calls"].as_array().unwrap().len(),
                2,
                "the resumed call stays in the assistant message of its batch"
            );
        } else {
            assert!(matches!(
                out,
                TurnOutcome::ApprovalRequired { ref name } if name == "todo_write"
            ));
            assert!(todos_of(&todos).is_empty());
        }
    }

    // 3. A cut-off stub settles as the error it was meant to be; it never runs.
    let dir = TestDir::new("tole-eco-resume-stub");
    write_crashed_session(
        &dir,
        "stub",
        (
            "edit_file",
            read_arg,
            ReplaySafety::Guarded,
            json!({ "ok": "edit_file" }),
        ),
        ("todo_write", todo_done, ReplaySafety::Never, true),
    );
    let mut reopened = JsonlStorage::open(dir.join("stub.jsonl")).unwrap();
    let (reg, todos) = registry(&["todo_write"], false, true);
    let mut p = MockProvider::scripted(vec![fin("after the crash")]);
    assert!(matches!(
        resume_turn(&mut reopened, &mut p, &reg).unwrap(),
        TurnOutcome::Final { .. }
    ));
    assert!(todos_of(&todos).is_empty(), "a stub never runs");
    assert_eq!(kinds(&reopened, "error").len(), 1);
}
