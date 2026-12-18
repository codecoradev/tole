//! Unit tests of `child_env`, moved out of `src/` (#1491 size offset): they only use the public API.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use tole_core::child_env::*;
use tole_core::handoff::Role;

fn env_of(vars: Vec<(&'static str, OsString)>) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = vars
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string_lossy().into_owned()))
        .collect();
    move |k| map.get(k).cloned()
}

fn launch(role: Option<(Role, PathBuf)>) -> ChildLaunch {
    ChildLaunch {
        id: "a-1f-2-0".into(),
        touch_log: PathBuf::from("/agents/touch.log"),
        mailbox_room: "agent-a-1f-2-0".into(),
        role,
        depth: 1,
        delegation: None,
        report: None,
        participant: false,
        discussion: None,
    }
}

/// #1039: every variable a scoped launch sets is on the list a launcher
/// clears first, so an inherited value can never survive into a helper.
#[test]
fn the_scope_variables_a_launch_sets_are_all_cleared_by_the_launcher() {
    let mut part = launch(None);
    part.participant = true;
    part.discussion = Some(DiscussionScope {
        id: "d-1".into(),
        tools: vec!["mcp_a_search".into()],
        granted: vec!["mcp_a_search".into()],
    });
    let set: Vec<&str> = part
        .vars()
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| k.starts_with("TOLE_DISCUSSION_") && *k != DISCUSSION_PARTICIPANT)
        .collect();
    assert_eq!(set.len(), SCOPE_VARS.len());
    for k in set {
        assert!(
            SCOPE_VARS.contains(&k),
            "{k} is set by a launch but never cleared"
        );
    }
}

/// #1039: a participant reads back the tools its owner allowed it, only
/// as a participant, and a malformed value can only narrow it.
#[test]
fn a_participant_reads_back_its_allowance_and_nothing_wider() {
    let scope = DiscussionScope {
        id: "d-1".into(),
        tools: vec!["mcp_a_search".into(), "mcp_a_scrape".into()],
        granted: vec!["mcp_a_search".into()],
    };
    let mut part = launch(None);
    part.participant = true;
    part.discussion = Some(scope.clone());
    assert_eq!(discussion_scope(&env_of(part.vars())), Some(scope.clone()));
    // Without the marker the scope is not read, so a stray variable on
    // an ordinary child changes nothing; the launch does not write it.
    let mut plain = launch(None);
    plain.discussion = Some(scope);
    let env = env_of(plain.vars());
    assert_eq!(env(DISCUSSION_TOOLS), None);
    assert_eq!(discussion_scope(&env), None);
    let stray = |k: &str| match k {
        DISCUSSION_ID => Some("d-1".to_string()),
        DISCUSSION_TOOLS => Some("mcp_a_search".to_string()),
        _ => None,
    };
    assert_eq!(discussion_scope(&stray), None);
    // A participant with bad values: no id, no valid tool, a granted
    // tool outside the allowed ones, a built-in name.
    let with = |id: &str, tools: &str, granted: &str| {
        let (id, tools, granted) = (id.to_string(), tools.to_string(), granted.to_string());
        move |k: &str| match k {
            DISCUSSION_PARTICIPANT => Some("1".to_string()),
            DISCUSSION_ID => Some(id.clone()),
            DISCUSSION_TOOLS => Some(tools.clone()),
            DISCUSSION_GRANTED => Some(granted.clone()),
            _ => None,
        }
    };
    assert_eq!(discussion_scope(&with("Bad Id", "mcp_a_b", "")), None);
    assert_eq!(discussion_scope(&with("d-1", "", "")), None);
    assert_eq!(
        discussion_scope(&with("d-1", "write_file,run_command", "")),
        None
    );
    let s = discussion_scope(&with("d-1", "write_file,mcp_a_b", "mcp_c_d,mcp_a_b")).unwrap();
    assert_eq!(
        (s.tools, s.granted),
        (vec!["mcp_a_b".into()], vec!["mcp_a_b".into()])
    );
}

/// The contract round trip: what the parent writes is exactly what the
/// child reads back.
#[test]
fn a_child_reads_back_what_its_parent_launched() {
    let env = env_of(launch(Some((Role::Fix, PathBuf::from("/agents/a/handoff.json")))).vars());
    assert_eq!(depth(&env), 1);
    assert_eq!(
        sibling(&env),
        Some(("a-1f-2-0".into(), PathBuf::from("/agents/touch.log")))
    );
    assert_eq!(
        role(&env),
        Some((Role::Fix, PathBuf::from("/agents/a/handoff.json")))
    );
    assert_eq!(env(MEMORY).as_deref(), Some("uteke"));
    assert_eq!(env(MEMORY_ROOM).as_deref(), Some("agent-a-1f-2-0"));

    let plain = env_of(launch(None).vars());
    assert_eq!(role(&plain), None, "no role without a role launch");
    assert_eq!(delegation(&plain), None);
    assert_eq!(delegation_report(&plain), None);
    assert!(!discussion_participant(&plain));
    let mut part = launch(None);
    part.participant = true;
    assert!(discussion_participant(&env_of(part.vars())));
    let mut rep = launch(None);
    rep.report = Some(PathBuf::from("/a/tole-agents/x/report.json"));
    let env = env_of(rep.vars());
    assert_eq!(
        delegation_report(&env),
        Some(PathBuf::from("/a/tole-agents/x/report.json"))
    );
    for bad in ["rel/report.json", "/a/other.json"] {
        let env = |k: &str| (k == DELEGATION_REPORT).then(|| bad.to_string());
        assert_eq!(delegation_report(&env), None, "{bad}");
    }

    let mut deep = launch(None);
    deep.depth = 2;
    deep.delegation = Some((PathBuf::from("/a/delegation.jsonl"), "g-1.2.1".into()));
    let env = env_of(deep.vars());
    assert_eq!(depth(&env), 2);
    assert_eq!(
        delegation(&env),
        Some((PathBuf::from("/a/delegation.jsonl"), "g-1.2.1".into()))
    );
    let rel = |k: &str| match k {
        DELEGATION_LOG => Some("rel.jsonl".into()),
        DELEGATION_NODE => Some("g.1".into()),
        _ => None,
    };
    assert_eq!(delegation(&rel), None, "a relative log is not trusted");
    for bad in [".", "..", ".g", "g.", "g..1", "G.1", "g/1"] {
        let env = |k: &str| match k {
            DELEGATION_LOG => Some("/a/delegation.jsonl".into()),
            DELEGATION_NODE => Some(bad.to_string()),
            _ => None,
        };
        assert_eq!(delegation(&env), None, "{bad:?}");
    }
}

#[test]
fn a_parent_process_reads_as_no_child() {
    let none = |_: &str| None;
    assert_eq!(depth(&none), 0);
    assert_eq!(sibling(&none), None);
    assert_eq!(role(&none), None);
}

#[test]
fn malformed_values_are_not_trusted() {
    let bad = |k: &str| match k {
        DEPTH => Some("one".into()),
        AGENT_ID => Some("../../etc".into()),
        TOUCH_LOG => Some("/x".into()),
        ROLE => Some("boss".into()),
        HANDOFF => Some("/x".into()),
        _ => None,
    };
    assert_eq!(depth(&bad), 0);
    assert_eq!(sibling(&bad), None);
    assert_eq!(role(&bad), None);
    let blank_handoff = |k: &str| match k {
        ROLE => Some("fix".into()),
        HANDOFF => Some("  ".into()),
        _ => None,
    };
    assert_eq!(role(&blank_handoff), None);
}
