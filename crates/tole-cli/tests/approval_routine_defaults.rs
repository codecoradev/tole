//! The built-in `routine` allow defaults (#1490): the decision for each tool and
//! argv on a fresh config, what a user list can narrow, and that Destructive
//! ignores every allow pattern (a deny still refuses it, #1548).

use serde_json::{json, Value};
use tole_cli::approver::{InteractiveApprover, PromptFn};
use tole_cli::trust::{expand_trust, tty_trust_for};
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
    tty_trust_for(&[], &[], true)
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
        // run_command: exact argv lines only, never a trailing `*`
        ("run_command", cmd("cargo build"), None, Allow),
        ("run_command", cmd("cargo build --workspace"), None, Allow),
        ("run_command", cmd("cargo test"), None, Allow),
        ("run_command", cmd("cargo test --workspace"), None, Allow),
        ("run_command", cmd("cargo check"), None, Allow),
        ("run_command", cmd("cargo check --workspace"), None, Allow),
        ("run_command", cmd("cargo clippy"), None, Allow),
        (
            "run_command",
            cmd("cargo clippy --workspace --all-targets"),
            None,
            Allow,
        ),
        ("run_command", cmd("cargo fmt"), None, Allow),
        ("run_command", cmd("cargo fmt --all"), None, Allow),
        ("run_command", cmd("cargo\ttest"), None, Allow),
        ("run_command", cmd("cargo build --release"), None, NoMatch),
        (
            "run_command",
            cmd("cargo test -p tole-core foo"),
            None,
            NoMatch,
        ),
        ("run_command", cmd("cargo test --config x"), None, NoMatch),
        (
            "run_command",
            cmd("cargo test --config 'target.x86_64-unknown-linux-gnu.runner=[\"sh\"]'"),
            None,
            NoMatch,
        ),
        (
            "run_command",
            cmd("cargo test -- --nocapture"),
            None,
            NoMatch,
        ),
        ("run_command", cmd("cargo fmt -- /etc/x"), None, NoMatch),
        (
            "run_command",
            cmd("cargo fmt --all -- /etc/x"),
            None,
            NoMatch,
        ),
        (
            "run_command",
            cmd("cargo build --manifest-path /x/Cargo.toml"),
            None,
            NoMatch,
        ),
        (
            "run_command",
            cmd("cargo build --target-dir /home/u/x"),
            None,
            NoMatch,
        ),
        (
            "run_command",
            cmd("cargo build --workspace --target-dir /x"),
            None,
            NoMatch,
        ),
        (
            "run_command",
            cmd("cargo check --manifest-path=/x"),
            None,
            NoMatch,
        ),
        (
            "run_command",
            cmd("cargo clippy --workspace -- -D warnings"),
            None,
            NoMatch,
        ),
        (
            "run_command",
            cmd("cargo clippy --all-targets"),
            None,
            NoMatch,
        ),
        ("run_command", cmd("cargo run"), None, NoMatch),
        ("run_command", cmd("cargo install evil"), None, NoMatch),
        ("run_command", cmd("cargo publish"), None, NoMatch),
        ("run_command", cmd("cargo"), None, NoMatch),
        ("run_command", cmd("cargo +nightly test"), None, NoMatch),
        ("run_command", cmd("cargo bench"), None, NoMatch),
        ("run_command", cmd("git status"), None, NoMatch),
        ("run_command", cmd("git diff --staged"), None, NoMatch),
        ("run_command", cmd("git log -5"), None, NoMatch),
        ("run_command", cmd("git show HEAD"), None, NoMatch),
        (
            "run_command",
            cmd("git show HEAD:f --output=/home/u/.bashrc"),
            None,
            NoMatch,
        ),
        (
            "run_command",
            cmd("git log --output=/home/u/x"),
            None,
            NoMatch,
        ),
        (
            "run_command",
            cmd("git diff --no-index /dev/null /home/u/.ssh/id_rsa"),
            None,
            NoMatch,
        ),
        ("run_command", cmd("git diff"), None, NoMatch),
        ("run_command", cmd("git push origin main"), None, NoMatch),
        (
            "run_command",
            cmd("git -c core.pager=x status"),
            None,
            NoMatch,
        ),
        ("run_command", cmd("git reset --hard"), None, NoMatch),
        ("run_command", cmd("cora review --staged"), None, NoMatch),
        ("run_command", cmd("cora brain x"), None, NoMatch),
        ("run_command", cmd("cora auth login"), None, NoMatch),
        ("run_command", cmd("rm -rf target"), None, NoMatch),
        ("run_command", cmd("sh -c 'cargo test'"), None, NoMatch),
        ("run_command", cmd("env cargo test"), None, NoMatch),
        ("run_command", cmd("/usr/bin/cargo test"), None, NoMatch),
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

struct YesPrompt;
impl PromptFn for YesPrompt {
    fn prompt(&self, _: &ToolRequest<'_>) -> Verdict {
        Verdict::Allow
    }
}

/// #1548: a deny pattern refuses a Destructive call before the prompt, on the
/// interactive face as on every other; with no deny the human is still asked.
#[test]
fn a_deny_pattern_refuses_destructive_before_the_prompt() {
    let none = Value::Null;
    let del = req("delete_file", Risk::Destructive, &none, Some("src/a.rs"));
    for deny in ["!delete_file", "!delete_*", "!*"] {
        let a = InteractiveApprover::new(YesPrompt)
            .with_allow_patterns(vec!["delete_file".into(), deny.into()])
            .with_auto_write(true);
        assert_eq!(a.decide(&del), Verdict::Deny, "{deny}");
    }
    // no deny: the human decides (here yes), patterns and --yes do not
    let a = InteractiveApprover::new(YesPrompt).with_allow_patterns(vec!["!write_file".into()]);
    assert_eq!(a.decide(&del), Verdict::Allow);
    let a = InteractiveApprover::new(NoPrompt)
        .with_allow_patterns(vec!["delete_file".into()])
        .with_auto_write(true);
    assert_eq!(a.decide(&del), Verdict::Deny);
}

#[test]
fn none_turns_the_defaults_off_and_other_presets_keep_them() {
    assert!(!fresh().is_empty());
    assert!(tty_trust_for(&["none".into()], &[], true).is_empty());
    assert!(tty_trust_for(&["NONE".into()], &[], true).is_empty());
    let internal = expand_trust(&["internal".into()]).unwrap();
    let both = tty_trust_for(&["internal".into()], &internal, true);
    assert!(both.contains(&"verify_package".to_string()) && both.contains(&"git".to_string()));
    // without a terminal nothing is added (CI, a pipe, `</dev/null`)
    assert!(tty_trust_for(&[], &[], false).is_empty());
    let internal2 = tty_trust_for(&["internal".into()], &internal, false);
    assert_eq!(internal2, internal, "no terminal: exactly what was asked");
    // an explicit `--trust routine` does not duplicate patterns
    let routine = expand_trust(&["routine".into()]).unwrap();
    let twice = tty_trust_for(&["routine".into()], &routine, true);
    assert_eq!(twice.len(), routine.len());
}

#[test]
fn a_user_list_narrows_the_defaults() {
    let none = Value::Null;
    let mut patterns = fresh();
    patterns.push("!git".into());
    patterns.push("!write_file".into());
    patterns.push("!run_command:cargo test".into());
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
