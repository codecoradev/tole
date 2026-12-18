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

/// `(tool, risk, input, target, expected offer)`.
type Case<'a> = (&'a str, Risk, Value, Option<&'a str>, Option<&'a str>);

fn run(line: &str, want: Option<&'static str>) -> Case<'static> {
    ("run_command", Risk::Write, cmd(line), None, want)
}

#[test]
fn only_a_positive_list_is_offered_and_a_command_only_as_its_exact_argv() {
    let none = Value::Null;
    let w = |t, target, want| -> Case<'static> { (t, Risk::Write, Value::Null, target, want) };
    let table: Vec<Case<'_>> = vec![
        w("todo_write", None, Some("todo_write")),
        w("git", None, Some("git")),
        // every other tool: no offer, whatever its name looks like
        w("job_start", None, None),
        w("job_poll", None, None),
        w("read_file_raw", None, None),
        w("gh", None, None),
        w("gitea", None, None),
        w("delegate", None, None),
        w("cron_create", None, None),
        w("agent_start", None, None),
        w("discuss", None, None),
        w("skill_propose", None, None),
        w("mcp_srv.tool", None, None),
        w("mcp__srv__tool", None, None),
        w("*", None, None),
        w("", None, None),
        ("delete_file", Risk::Destructive, none.clone(), None, None),
        ("git", Risk::Destructive, none.clone(), None, None),
        ("todo_write", Risk::ReadOnly, none.clone(), None, None),
        // the file tools keep the path guard, and need a target it covers
        w("write_file", Some("src/a.rs"), Some("write_file@workspace")),
        w("edit_file", Some("src/a.rs"), Some("edit_file@workspace")),
        w("write_file", Some(".git/hooks/pre-commit"), None),
        w("write_file", Some("Cargo.toml"), None),
        w("write_file", None, None),
        // run_command: the exact argv, never a wildcard
        run("cargo test", Some("run_command:cargo test")),
        run(
            "cargo test --release",
            Some("run_command:cargo test --release"),
        ),
        run(
            "cargo clippy --workspace",
            Some("run_command:cargo clippy --workspace"),
        ),
        run("ls", Some("run_command:ls")),
        run("grep -n foo", Some("run_command:grep -n foo")),
        run("wc -l", Some("run_command:wc -l")),
        // refused: not read-only programs (git has its own tool), or a path
        run("git status", None),
        run("git log", None),
        run("diff a b", None),
        run("uniq", None),
        run("cora review", None),
        run("rustfmt x.rs", None),
        run("grep -n foo src/a.rs", None),
        run("cat a/b", None),
        run("grep --file=/etc/x y", None),
        run("grep --file=x y", None),
        run("grep -f/abs y", None),
        run("grep -fx y", None),
        run("grep --from-file=/x y", None),
        run("rg --ignore-file=x y", None),
        run("rg -ofoo x", None),
        run("rg -Ocmd x", None),
        run("rg -no x", None),
        run("rg -cx y", None),
        run("rg --pre=x y", None),
        run("rg --pre x y", None),
        run("rg --hostname-bin=x y", None),
        run("rg --output-directory=x y", None),
        run("rg --output-directory x y", None),
        run("cargo test -Zunstable-options", None),
        // cargo: a positive subcommand list
        run("cargo build", Some("run_command:cargo build")),
        run("cargo check", Some("run_command:cargo check")),
        run("cargo clippy", Some("run_command:cargo clippy")),
        run("cargo fmt --all", Some("run_command:cargo fmt --all")),
        run("cargo doc", Some("run_command:cargo doc")),
        run("cargo tree", Some("run_command:cargo tree")),
        run("cargo metadata", Some("run_command:cargo metadata")),
        run("cargo add serde", None),
        run("cargo update", None),
        run("cargo fetch", None),
        run("cargo vendor", None),
        run("cargo fix", None),
        run("cargo clean", None),
        run("cargo new x", None),
        run("cargo init", None),
        run("cargo package", None),
        run("cargo remove x", None),
        run("cargo clippy --fix", None),
        run("cargo clippy --fix --allow-dirty", None),
        run("cargo fmt --allow-staged", None),
        run("cargo build --allow-no-vcs", None),
        run("cargo", None),
        run("cargo --version", None),
        // refused: flags that write, read elsewhere or run another program
        run("git show HEAD:f --output=/home/u/.bashrc", None),
        run("git log --output=x", None),
        run("git diff --no-index /dev/null x", None),
        run("git -c core.x=y status", None),
        run("git -C /etc status", None),
        run("cargo test --config target.x.runner=[y]", None),
        run("cargo build --manifest-path /x/Cargo.toml", None),
        run("cargo build --target-dir /tmp/x", None),
        run("cargo fmt -- /etc/x", None),
        run("rg --pre ./x foo", None),
        run("cat /etc/passwd", None),
        run("cat ../x", None),
        run("cat ~/.ssh/id_rsa", None),
        // refused: publish, run, history rewrite, fetch, runners and wrappers
        run("git push origin main", None),
        run("git pull", None),
        run("git bisect run ./x", None),
        run("cargo install evil", None),
        run("cargo run", None),
        run("npm run x", None),
        run("go run .", None),
        run("make", None),
        run("sh -c 'rm -rf /'", None),
        run("env rm x", None),
        run("python3 x.py", None),
        run("curl http://x", None),
        run("rm -rf x", None),
        run("/usr/bin/git status", None),
        run("./cargo test", None),
        // refused: globs, separators, quoting that cannot round-trip
        run("cargo te*t", None),
        run("cargo test *", None),
        run("cargo test; rm x", None),
        run("cargo test 'a b'", None),
        run("", None),
        ("run_command", Risk::Write, none.clone(), None, None),
    ];
    for (tool, risk, input, target, want) in table {
        let r = req(tool, risk, &input, target);
        let got = grant_pattern(&r);
        assert_eq!(got.as_deref(), want, "{tool} {input} {target:?}");
        if tool == "run_command" {
            // nothing offered for a command may carry a wildcard
            assert!(got.is_none_or(|p| !p.contains(['*', '?'])), "{input}");
        }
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
