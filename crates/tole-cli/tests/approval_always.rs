//! "Always allow this tool" (#1490): the pattern an `a` answer saves, the edit
//! of the user config, and the approver and stdio prompt around them.

#![cfg(feature = "shell-tools")]

use serde_json::{json, Value};
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use tole_cli::approval_grant::grant_pattern;
use tole_cli::approver::{GrantSink, InteractiveApprover, Offer, PromptAnswer, PromptFn};
use tole_cli::stdio_prompt::{ask_offer, render_offer};
use tole_core::approval::{Approver, ToolRequest, Verdict};
use tole_core::tool::Risk;

fn req<'a>(tool: &'a str, risk: Risk, input: &'a Value, target: Option<&str>) -> ToolRequest<'a> {
    ToolRequest {
        tool,
        risk,
        input,
        description: "d".into(),
        target: target.map(str::to_string),
        summary: None,
    }
}

fn cmd(line: &str) -> Value {
    json!({ "command": line })
}

#[test]
fn the_pattern_is_exact_narrow_and_never_for_destructive() {
    let none = Value::Null;
    type Case<'a> = (&'a str, Risk, Value, Option<&'a str>, Option<&'a str>);
    let table: Vec<Case<'_>> = vec![
        (
            "todo_write",
            Risk::Write,
            none.clone(),
            None,
            Some("todo_write"),
        ),
        (
            "mcp_srv.tool",
            Risk::Write,
            none.clone(),
            None,
            Some("mcp_srv.tool"),
        ),
        ("delete_file", Risk::Destructive, none.clone(), None, None),
        ("anything", Risk::ReadOnly, none.clone(), None, None),
        // glob or odd characters in a name: no offer
        ("*", Risk::Write, none.clone(), None, None),
        ("a?b", Risk::Write, none.clone(), None, None),
        ("a b", Risk::Write, none.clone(), None, None),
        ("", Risk::Write, none.clone(), None, None),
        // the file tools keep the path guard, and need a target it covers
        (
            "write_file",
            Risk::Write,
            none.clone(),
            Some("src/a.rs"),
            Some("write_file@workspace"),
        ),
        (
            "edit_file",
            Risk::Write,
            none.clone(),
            Some("src/a.rs"),
            Some("edit_file@workspace"),
        ),
        (
            "write_file",
            Risk::Write,
            none.clone(),
            Some(".git/hooks/pre-commit"),
            None,
        ),
        (
            "write_file",
            Risk::Write,
            none.clone(),
            Some("Cargo.toml"),
            None,
        ),
        ("write_file", Risk::Write, none.clone(), None, None),
        // run_command: program and subcommand only
        (
            "run_command",
            Risk::Write,
            cmd("cargo test --release"),
            None,
            Some("run_command:cargo test *"),
        ),
        (
            "run_command",
            Risk::Write,
            cmd("git status"),
            None,
            Some("run_command:git status *"),
        ),
        (
            "run_command",
            Risk::Write,
            cmd("ls"),
            None,
            Some("run_command:ls"),
        ),
        (
            "run_command",
            Risk::Write,
            cmd("git push origin main"),
            None,
            None,
        ),
        (
            "run_command",
            Risk::Write,
            cmd("git -c core.x=y status"),
            None,
            None,
        ),
        (
            "run_command",
            Risk::Write,
            cmd("cargo install evil"),
            None,
            None,
        ),
        (
            "run_command",
            Risk::Write,
            cmd("sh -c 'rm -rf /'"),
            None,
            None,
        ),
        ("run_command", Risk::Write, cmd("env rm x"), None, None),
        ("run_command", Risk::Write, cmd("python3 x.py"), None, None),
        ("run_command", Risk::Write, cmd("curl http://x"), None, None),
        ("run_command", Risk::Write, cmd("rm -rf x"), None, None),
        (
            "run_command",
            Risk::Write,
            cmd("/usr/bin/git status"),
            None,
            None,
        ),
        ("run_command", Risk::Write, cmd("./cargo test"), None, None),
        ("run_command", Risk::Write, cmd("cargo te*t"), None, None),
        (
            "run_command",
            Risk::Write,
            cmd("cargo test; rm x"),
            None,
            None,
        ),
        ("run_command", Risk::Write, cmd(""), None, None),
        ("run_command", Risk::Write, none.clone(), None, None),
    ];
    for (tool, risk, input, target, want) in table {
        let r = req(tool, risk, &input, target);
        assert_eq!(
            grant_pattern(&r).as_deref(),
            want,
            "{tool} {input} {target:?}"
        );
    }
}

struct Said(
    Mutex<Vec<PromptAnswer>>,
    Mutex<Vec<Option<Offer>>>,
    Mutex<Vec<String>>,
);
impl PromptFn for Said {
    fn prompt(&self, _: &ToolRequest<'_>) -> Verdict {
        Verdict::Deny
    }
    fn prompt_offer(&self, _: &ToolRequest<'_>, offer: Option<&Offer>) -> PromptAnswer {
        self.1.lock().unwrap().push(offer.cloned());
        self.0.lock().unwrap().pop().unwrap_or(PromptAnswer::Deny)
    }
    fn note(&self, t: &str) {
        self.2.lock().unwrap().push(t.to_string());
    }
}

struct Sink(Mutex<Vec<String>>, bool);
impl GrantSink for Sink {
    fn offer(&self, r: &ToolRequest<'_>) -> Option<Offer> {
        Some(Offer {
            pattern: r.tool.to_string(),
            saves_to: "x".into(),
        })
    }
    fn persist(&self, p: &str) -> Result<String, String> {
        if self.1 {
            return Err("disk full".into());
        }
        self.0.lock().unwrap().push(p.to_string());
        Ok(format!("saved {p}"))
    }
}

fn approver(
    answers: Vec<PromptAnswer>,
    fail: bool,
) -> (InteractiveApprover<Handle>, Arc<Said>, Arc<Sink>) {
    let said = Arc::new(Said(
        Mutex::new(answers),
        Mutex::default(),
        Mutex::default(),
    ));
    let sink = Arc::new(Sink(Mutex::default(), fail));
    let a = InteractiveApprover::new(Handle(said.clone())).with_grants(Some(sink.clone()));
    (a, said, sink)
}

struct Handle(Arc<Said>);
impl PromptFn for Handle {
    fn prompt(&self, r: &ToolRequest<'_>) -> Verdict {
        (*self.0).prompt(r)
    }
    fn prompt_offer(&self, r: &ToolRequest<'_>, o: Option<&Offer>) -> PromptAnswer {
        (*self.0).prompt_offer(r, o)
    }
    fn note(&self, t: &str) {
        (*self.0).note(t)
    }
}

#[test]
fn always_runs_this_call_saves_and_stops_asking() {
    let (a, said, sink) = approver(vec![PromptAnswer::Always], false);
    let v = Value::Null;
    assert_eq!(
        a.decide(&req("todo_write", Risk::Write, &v, None)),
        Verdict::Allow
    );
    assert_eq!(*sink.0.lock().unwrap(), ["todo_write"]);
    assert_eq!(said.2.lock().unwrap().len(), 1);
    // the same tool no longer prompts in this session; another tool still does
    assert_eq!(
        a.decide(&req("todo_write", Risk::Write, &v, None)),
        Verdict::Allow
    );
    assert_eq!(said.1.lock().unwrap().len(), 1);
    assert_eq!(
        a.decide(&req("other", Risk::Write, &v, None)),
        Verdict::Deny
    );
}

#[test]
fn a_failed_save_still_runs_this_call_and_says_so() {
    let (a, said, _) = approver(vec![PromptAnswer::Always], true);
    let v = Value::Null;
    assert_eq!(
        a.decide(&req("todo_write", Risk::Write, &v, None)),
        Verdict::Allow
    );
    assert!(said.2.lock().unwrap()[0].contains("not saved"));
}

#[test]
fn destructive_is_never_offered_and_always_is_a_denial() {
    let (a, said, sink) = approver(vec![PromptAnswer::Always, PromptAnswer::Always], false);
    let v = Value::Null;
    assert_eq!(
        a.decide(&req("delete_file", Risk::Destructive, &v, None)),
        Verdict::Deny
    );
    assert_eq!(said.1.lock().unwrap()[0], None);
    assert!(sink.0.lock().unwrap().is_empty());
    // not remembered either: the next call prompts again
    assert_eq!(
        a.decide(&req("delete_file", Risk::Destructive, &v, None)),
        Verdict::Deny
    );
    assert_eq!(said.1.lock().unwrap().len(), 2);
}

#[test]
fn an_always_nobody_offered_is_a_denial() {
    // no sink: nothing is offered, a prompter that answers Always anyway is denied
    let said = Arc::new(Said(
        Mutex::new(vec![PromptAnswer::Always]),
        Mutex::default(),
        Mutex::default(),
    ));
    let a = InteractiveApprover::new(Handle(said.clone()));
    assert_eq!(
        a.decide(&req("todo_write", Risk::Write, &Value::Null, None)),
        Verdict::Deny
    );
    assert_eq!(said.1.lock().unwrap()[0], None);
}

fn ask(offer: Option<&Offer>, input: &str, risk: Risk) -> PromptAnswer {
    let v = Value::Null;
    let r = req("todo_write", risk, &v, None);
    ask_offer(
        &r,
        offer,
        &mut Cursor::new(input.to_string()),
        &mut Vec::new(),
    )
}

#[test]
fn the_stdio_prompt_takes_a_only_when_offered() {
    let o = Offer {
        pattern: "todo_write".into(),
        saves_to: "the config".into(),
    };
    assert_eq!(ask(Some(&o), "a\n", Risk::Write), PromptAnswer::Always);
    assert_eq!(ask(Some(&o), "ALWAYS\n", Risk::Write), PromptAnswer::Always);
    assert_eq!(ask(Some(&o), "y\n", Risk::Write), PromptAnswer::Once);
    assert_eq!(ask(Some(&o), "\n", Risk::Write), PromptAnswer::Deny);
    assert_eq!(ask(Some(&o), "ay\n", Risk::Write), PromptAnswer::Deny);
    assert_eq!(ask(Some(&o), "", Risk::Write), PromptAnswer::Deny);
    assert_eq!(ask(None, "a\n", Risk::Destructive), PromptAnswer::Deny);
    assert_eq!(ask(None, "always\n", Risk::Write), PromptAnswer::Deny);
    let v = Value::Null;
    let plain = render_offer(&req("t", Risk::Destructive, &v, None), None);
    assert!(
        plain.contains("[y/N]") && !plain.contains("always"),
        "{plain}"
    );
    let with = render_offer(&req("t", Risk::Write, &v, None), Some(&o));
    assert!(
        with.contains("[y/a/N]") && with.contains("`todo_write`"),
        "{with}"
    );
}

#[test]
fn the_prompt_shows_the_pattern_on_one_line() {
    let o = Offer {
        pattern: "x\nforged: [y]".into(),
        saves_to: "a\u{1b}[2Jb".into(),
    };
    let v = Value::Null;
    let text = render_offer(&req("t", Risk::Write, &v, None), Some(&o));
    assert!(
        !text.contains('\u{1b}') && !text.contains("\nforged"),
        "{text:?}"
    );
}
