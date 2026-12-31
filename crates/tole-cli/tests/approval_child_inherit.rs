//! A child does not inherit the implicit terminal `routine` defaults (#1547).
//! An interactive face at a terminal appends the built-in `routine` patterns to
//! its own allow list (#1490); a delegated child and an `agent_start` child run
//! detached with nobody watching, so the list they inherit drops that tail and
//! keeps the owner's entries, every deny and an explicit `--trust routine`.

#![cfg(feature = "shell-tools")]

mod common;
use common::TestDir;

use serde_json::json;
use tole_cli::session::assemble::{roster_for, FacePolicy, RosterInputs};
use tole_cli::trust::{child_allows, expand_trust, tty_trust_for};
use tole_core::approval::AllowlistApprover;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|p| p.to_string()).collect()
}

/// The interactive face's list as `main` builds it: the owner's `allow`, then
/// `tty_trust_for`; and the implicit tail `main` records for the host.
fn interactive(allow: &[&str], names: &[&str], terminal: bool) -> (Vec<String>, Vec<String>) {
    let names = s(names);
    let extra = expand_trust(&names).unwrap();
    let tty = tty_trust_for(&names, &extra, terminal);
    let implicit = tty[extra.len()..].to_vec();
    let mut list = s(allow);
    list.extend(tty);
    (list, implicit)
}

/// What the `delegate` and `agent_start` tools of a CLI roster say their child
/// inherits, built from `inherit` as the face's registry passes it.
fn child_views(inherit: &[String], name: &str) -> (String, String) {
    let base = TestDir::new(name);
    let setup = tole_cli::delegate::Setup {
        data_dir: Some(base.join("data")),
        ..Default::default()
    };
    let roster = roster_for(
        &FacePolicy::CLI,
        RosterInputs {
            workspace: base.path().to_path_buf(),
            plan_mode: false,
            allow_patterns: inherit,
            agents_worktree: false,
            delegation: Some(&setup),
            mcp_specs: &[],
        },
    )
    .unwrap();
    let reg = tole_cli::tool_roster::build(AllowlistApprover::allow_only(vec![]), roster).unwrap();
    let delegate = reg.get("delegate").expect("delegate on the CLI face");
    let start = reg.get("agent_start").expect("agent_start on the CLI face");
    (
        delegate.describe(&json!({ "task": "t" })),
        start.describe(&json!({ "prompt": "t" })),
    )
}

#[test]
fn a_delegated_child_and_an_agent_start_child_get_no_implicit_routine_pattern() {
    let (list, implicit) = interactive(&["git", "!write_file", "uteke_*"], &[], true);
    assert!(list.contains(&"run_command:cargo test".to_string()));
    assert!(!implicit.is_empty());
    let inherit = child_allows(&list, &implicit);
    // the owner's entries (an explicit `git` too) and the deny stay
    assert_eq!(inherit, s(&["git", "!write_file", "uteke_*"]));
    let (delegate, start) = child_views(&inherit, "child-inherit");
    for view in [&delegate, &start] {
        for p in ["run_command:cargo", "write_file@workspace", "todo_write"] {
            assert!(!view.contains(p), "{p} reached a child: {view}");
        }
        assert!(
            view.contains("!write_file") && view.contains("uteke_*"),
            "{view}"
        );
    }
}

#[test]
fn an_explicit_routine_trust_is_the_owners_choice_and_is_inherited() {
    let (list, implicit) = interactive(&[], &["routine"], true);
    assert!(implicit.is_empty());
    let inherit = child_allows(&list, &implicit);
    assert_eq!(inherit, expand_trust(&s(&["routine"])).unwrap());
    let (delegate, start) = child_views(&inherit, "child-inherit-explicit");
    assert!(delegate.contains("run_command:cargo test"), "{delegate}");
    assert!(start.contains("run_command:cargo test"), "{start}");
}

#[test]
fn a_list_without_the_implicit_tail_is_kept() {
    // no terminal: nothing was added, nothing is dropped
    let (list, implicit) = interactive(&["git"], &["internal"], false);
    assert!(implicit.is_empty());
    assert_eq!(child_allows(&list, &implicit), list);
    // a face that never appended the defaults (mission at a terminal) keeps
    // its own list, the owner's `git` included
    let (_, implicit) = interactive(&[], &[], true);
    let mission = s(&["git", "!gh"]);
    assert_eq!(child_allows(&mission, &implicit), mission);
    // `none` turns the defaults off: nothing implicit
    let (list, implicit) = interactive(&["git"], &["none"], true);
    assert!(implicit.is_empty());
    assert_eq!(child_allows(&list, &implicit), s(&["git"]));
}
