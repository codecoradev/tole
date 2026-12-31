use super::*;
use serde_json::json;

#[test]
fn repo_override_resolves_and_validates() {
    let t = GhTool::new("codecoradev/tole");
    // valid override shows in the audit line
    let line = t
        .command_line(&json!({"op": "issue_view", "number": "5", "repo": "other/team"}))
        .unwrap();
    assert!(line.contains("--repo other/team"), "{line}");
    // absent/empty falls back to the registration default
    let line = t
        .command_line(&json!({"op": "issue_view", "number": "5"}))
        .unwrap();
    assert!(line.contains("--repo codecoradev/tole"), "{line}");
    // malformed / traversal / dash refused before spawning
    assert!(t
        .command_line(&json!({"op": "issue_view", "number": "5", "repo": "../x"}))
        .is_err());
    assert!(t
        .command_line(&json!({"op": "issue_view", "number": "5", "repo": "-o/x"}))
        .is_err());
    assert!(t
        .command_line(&json!({"op": "issue_view", "number": "5", "repo": "owner"}))
        .is_err());
}

#[test]
fn numbers_accept_integer_json() {
    let t = GhTool::new("codecoradev/tole");
    let line = t
        .command_line(&json!({"op": "issue_view", "number": 164}))
        .unwrap();
    assert!(line.contains("164"), "{line}");
    // negative / fractional integers still refused
    assert!(t
        .command_line(&json!({"op": "issue_view", "number": -1}))
        .is_err());
    assert!(t
        .command_line(&json!({"op": "issue_list", "limit": 1.5}))
        .is_err());
}

#[test]
fn classified_write() {
    let t = GhTool::new("codecoradev/tole");
    assert_eq!(t.risk(), Risk::Write);
}

#[test]
fn command_line_shows_exact_invocation() {
    let t = GhTool::new("codecoradev/tole");
    let line = t
        .command_line(&json!({
            "op": "issue_comment",
            "number": "7",
            "body": "Fixed in abc123"
        }))
        .unwrap();
    assert_eq!(
        line,
        "gh issue comment 7 --body 'Fixed in abc123' --repo codecoradev/tole"
    );
}

#[test]
fn rejects_unknown_op() {
    let t = GhTool::new("codecoradev/tole");
    assert!(t.command_line(&json!({ "op": "repo_delete" })).is_err());
    assert!(t.command_line(&json!({})).is_err());
}

#[test]
fn read_ops_build_expected_argv() {
    let t = GhTool::new("codecoradev/tole");
    // issue_view
    let line = t
        .command_line(&json!({ "op": "issue_view", "number": "33" }))
        .unwrap();
    assert_eq!(
        line,
        format!(
            "gh issue view 33 --json '{}' --repo codecoradev/tole",
            ISSUE_VIEW_FIELDS
        )
    );
    // pr_view
    let line = t
        .command_line(&json!({ "op": "pr_view", "number": "34" }))
        .unwrap();
    assert_eq!(
        line,
        format!(
            "gh pr view 34 --json '{}' --repo codecoradev/tole",
            PR_VIEW_FIELDS
        )
    );
    // issue_list default
    let line = t.command_line(&json!({ "op": "issue_list" })).unwrap();
    assert_eq!(
        line,
        format!(
            "gh issue list --json '{}' --repo codecoradev/tole",
            ISSUE_LIST_FIELDS
        )
    );
    // issue_list with state + limit
    let line = t
        .command_line(&json!({ "op": "issue_list", "state": "closed", "limit": "10" }))
        .unwrap();
    assert_eq!(
        line,
        format!(
            "gh issue list --json '{}' --state closed --limit 10 --repo codecoradev/tole",
            ISSUE_LIST_FIELDS
        )
    );
}

#[test]
fn read_ops_reject_injection() {
    let t = GhTool::new("codecoradev/tole");
    // number must be digits
    assert!(t
        .command_line(&json!({ "op": "issue_view", "number": "--repo" }))
        .is_err());
    assert!(t
        .command_line(&json!({ "op": "pr_view", "number": "web" }))
        .is_err());
    // state whitelist
    assert!(t
        .command_line(&json!({ "op": "issue_list", "state": "--limit" }))
        .is_err());
    assert!(t
        .command_line(&json!({ "op": "issue_list", "state": "OPEN" }))
        .is_err());
    // limit digits + range
    assert!(t
        .command_line(&json!({ "op": "issue_list", "limit": "--repo" }))
        .is_err());
    assert!(t
        .command_line(&json!({ "op": "issue_list", "limit": "999" }))
        .is_err());
    // missing number
    assert!(t.command_line(&json!({ "op": "issue_view" })).is_err());
}

#[test]
fn rejects_missing_fields() {
    let t = GhTool::new("codecoradev/tole");
    // body missing
    assert!(t
        .command_line(&json!({ "op": "issue_comment", "number": "7" }))
        .is_err());
    // number missing
    assert!(t
        .command_line(&json!({ "op": "issue_comment", "body": "x" }))
        .is_err());
}

#[test]
fn rejects_argument_injection() {
    let t = GhTool::new("codecoradev/tole");
    // number: must be digits — no flags, no repo redirects.
    assert!(t
        .command_line(&json!({
            "op": "issue_comment", "number": "--repo", "body": "x"
        }))
        .is_err());
    // base: branch-name charset only.
    assert!(t
        .command_line(&json!({
            "op": "pr_create", "title": "t", "body": "b", "base": "--flag"
        }))
        .is_err());
    assert!(t
        .command_line(&json!({
            "op": "pr_create", "title": "t", "body": "b", "base": "evil branch;rm"
        }))
        .is_err());
    // title: never a leading dash.
    assert!(t
        .command_line(&json!({
            "op": "issue_create", "title": "--web", "body": "b"
        }))
        .is_err());
    // body: payload of --body; clap consumes it as a value, but the
    // audit string still quotes anything dash-led.
    assert!(t
        .command_line(&json!({
            "op": "issue_comment", "number": "7", "body": "--repo x/y"
        }))
        .is_ok());
}

#[test]
fn fake_gh_binary_end_to_end() {
    // Write a fake `gh` shell script that records its argv to a file
    // and exits 0. Proves the tool spawns *exactly* the whitelisted
    // argv — no shell interpolation surprises.
    let dir = crate::test_dir::TestDir::new("tole-gh");
    let bin = dir.join("gh");
    let log = dir.join("argv.log");
    crate::test_dir::write_executable(
        &bin,
        format!(
            "#!/bin/sh\necho \"$@\" > {}\necho https://example/pr/1\n",
            log.display()
        ),
    );
    let t = GhTool::new("codecoradev/tole").with_bin(&bin);
    let out = t
        .execute(json!({
            "op": "pr_create",
            "title": "feat: x",
            "body": "body text",
            "base": "develop",
        }))
        .unwrap();
    assert_eq!(out["url"], json!("https://example/pr/1"));
    let recorded = std::fs::read_to_string(&log).unwrap();
    assert_eq!(
        recorded.trim(),
        "pr create --title feat: x --body body text --base develop --repo codecoradev/tole"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pr_create_passes_and_validates_head() {
    let t = GhTool::new("codecoradev/tole");
    // head must actually reach the argv (it was silently dropped
    // before — CodeCora scan 2026-09-18).
    let joined = t
        .command_line(
            &json!({"op":"pr_create","title":"t","body":"b","base":"develop","head":"feat/x"}),
        )
        .unwrap();
    assert!(joined.contains("--head feat/x"), "cmd: {joined}");
    assert!(joined.contains("--base develop"));
    // Invalid branch names refuse.
    assert!(t
            .command_line(&json!({"op":"pr_create","title":"t","body":"b","base":"develop","head":"--upload-pack=x"}))
            .is_err());
    // Absent head stays absent (gh falls back to the current branch).
    let joined = t
        .command_line(&json!({"op":"pr_create","title":"t","body":"b","base":"develop"}))
        .unwrap();
    assert!(!joined.contains("--head"));
}
