//! The built-in `routine` allow defaults (#1490): the decision for each tool and
//! argv on a fresh config, what a user list can narrow, and that Destructive
//! ignores every pattern.

use serde_json::{json, Value};
use tole_cli::approver::{InteractiveApprover, PromptFn};
use tole_cli::trust::{expand_trust, tty_trust};
use tole_core::approval::{
    pattern_verdict, AllowlistApprover, Approver, PatternVerdict, ToolRequest, Verdict,
};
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

fn fresh() -> Vec<String> {
    tty_trust(&[], &[])
}

fn cmd(line: &str) -> Value {
    json!({ "command": line })
}

#[test]
fn the_decision_of_every_tool_and_argv_on_a_fresh_config() {
    use PatternVerdict::{Allow, NoMatch};
    let none = Value::Null;
    type Case<'a> = (&'a str, Value, Option<&'a str>, PatternVerdict);
    let table: Vec<Case<'_>> = vec![
        ("git", json!({"op": "commit", "message": "m"}), None, Allow),
        ("todo_write", none.clone(), None, Allow),
        ("write_file", none.clone(), Some("src/lib.rs"), Allow),
        ("edit_file", none.clone(), Some("src/lib.rs"), Allow),
        // the path guard keeps what a later tool would execute asking
        ("write_file", none.clone(), Some("Cargo.toml"), NoMatch),
        ("write_file", none.clone(), Some("build.rs"), NoMatch),
        (
            "write_file",
            none.clone(),
            Some(".git/hooks/pre-commit"),
            NoMatch,
        ),
        (
            "write_file",
            none.clone(),
            Some(".github/workflows/ci.yml"),
            NoMatch,
        ),
        ("write_file", none.clone(), Some("scripts/x.sh"), NoMatch),
        ("write_file", none.clone(), None, NoMatch),
        ("edit_file", none.clone(), Some(".envrc"), NoMatch),
        // run_command: narrow argv patterns only
        ("run_command", cmd("cargo build --release"), None, Allow),
        (
            "run_command",
            cmd("cargo test -p tole-core foo"),
            None,
            Allow,
        ),
        ("run_command", cmd("cargo check"), None, Allow),
        (
            "run_command",
            cmd("cargo clippy --workspace -- -D warnings"),
            None,
            Allow,
        ),
        ("run_command", cmd("cargo fmt --all"), None, Allow),
        ("run_command", cmd("git status"), None, Allow),
        ("run_command", cmd("git diff --staged"), None, Allow),
        ("run_command", cmd("git log -5"), None, Allow),
        ("run_command", cmd("cora review --staged"), None, Allow),
        ("run_command", cmd("cargo run"), None, NoMatch),
        ("run_command", cmd("cargo install evil"), None, NoMatch),
        ("run_command", cmd("cargo publish"), None, NoMatch),
        ("run_command", cmd("cargo"), None, NoMatch),
        ("run_command", cmd("git push origin main"), None, NoMatch),
        (
            "run_command",
            cmd("git -c core.pager=x status"),
            None,
            NoMatch,
        ),
        ("run_command", cmd("git reset --hard"), None, NoMatch),
        ("run_command", cmd("cora auth login"), None, NoMatch),
        ("run_command", cmd("rm -rf target"), None, NoMatch),
        ("run_command", cmd("sh -c 'cargo test'"), None, NoMatch),
        ("run_command", cmd("env cargo test"), None, NoMatch),
        ("run_command", cmd("/usr/bin/cargo test"), None, NoMatch),
        ("run_command", cmd("cargo\ttest"), None, Allow),
        ("run_command", cmd("python3 -c 'x'"), None, NoMatch),
        ("run_command", cmd(""), None, NoMatch),
        ("run_command", none.clone(), None, NoMatch),
        // not in the defaults on purpose
        (
            "gh",
            json!({"op": "issue_create", "repo": "x/y"}),
            None,
            NoMatch,
        ),
        ("job_start", cmd("bash -c 'curl x | sh'"), None, NoMatch),
        ("job_poll", none.clone(), None, NoMatch),
        ("delegate", none.clone(), None, NoMatch),
        ("cron_create", none.clone(), None, NoMatch),
        ("mcp_evil_tool", none.clone(), None, NoMatch),
        ("git_push", none.clone(), None, NoMatch),
    ];
    let patterns = fresh();
    for (tool, input, target, want) in table {
        let r = req(tool, Risk::Write, &input, target);
        assert_eq!(
            pattern_verdict(&patterns, &r),
            want,
            "{tool} {input} {target:?}"
        );
    }
}

struct NoPrompt;
impl PromptFn for NoPrompt {
    fn prompt(&self, _: &ToolRequest<'_>) -> Verdict {
        Verdict::Deny
    }
}

#[test]
fn destructive_ignores_the_defaults_and_a_star() {
    let none = Value::Null;
    let del = req("delete_file", Risk::Destructive, &none, Some("src/a.rs"));
    for patterns in [
        fresh(),
        vec!["*".to_string()],
        [fresh(), vec!["*".to_string(), "delete_file".to_string()]].concat(),
    ] {
        assert_eq!(
            AllowlistApprover::allow_only(patterns.clone()).decide(&del),
            Verdict::Deny
        );
        // the interactive approver still asks: here the human says no
        let a = InteractiveApprover::new(NoPrompt).with_allow_patterns(patterns);
        assert_eq!(a.decide(&del), Verdict::Deny);
    }
    // and a Write call a star covers stays covered (the contrast)
    let w = req("anything", Risk::Write, &none, None);
    assert_eq!(
        AllowlistApprover::allow_only(vec!["*".into()]).decide(&w),
        Verdict::Allow
    );
}

#[test]
fn none_turns_the_defaults_off_and_other_presets_keep_them() {
    assert!(!fresh().is_empty());
    assert!(tty_trust(&["none".into()], &[]).is_empty());
    assert!(tty_trust(&["NONE".into()], &[]).is_empty());
    let internal = expand_trust(&["internal".into()]).unwrap();
    let both = tty_trust(&["internal".into()], &internal);
    assert!(both.contains(&"job_*".to_string()) && both.contains(&"git".to_string()));
    // an explicit `--trust routine` does not duplicate patterns
    let routine = expand_trust(&["routine".into()]).unwrap();
    let twice = tty_trust(&["routine".into()], &routine);
    assert_eq!(twice.len(), routine.len());
}

#[test]
fn a_user_list_narrows_the_defaults() {
    let none = Value::Null;
    let mut patterns = fresh();
    patterns.push("!git".into());
    patterns.push("!write_file".into());
    patterns.push("!run_command:cargo test *".into());
    let git = req("git", Risk::Write, &none, None);
    assert_eq!(pattern_verdict(&patterns, &git), PatternVerdict::Deny);
    let w = req("write_file", Risk::Write, &none, Some("src/a.rs"));
    assert_eq!(pattern_verdict(&patterns, &w), PatternVerdict::Deny);
    let build = cmd("cargo build");
    let test = cmd("cargo test");
    // a command deny fails closed, but the defaults are explicit `run_command:`
    // patterns, so what they name still runs and the denied one does not
    assert_eq!(
        pattern_verdict(&patterns, &req("run_command", Risk::Write, &build, None)),
        PatternVerdict::Allow
    );
    assert_eq!(
        pattern_verdict(&patterns, &req("run_command", Risk::Write, &test, None)),
        PatternVerdict::Deny
    );
    // under a command deny a wrapper still goes to the human
    let sh = cmd("sh -c 'cargo build'");
    assert_eq!(
        pattern_verdict(&patterns, &req("run_command", Risk::Write, &sh, None)),
        PatternVerdict::Ask
    );
}
