//! A deny pattern is final on the unattended faces too (#1546): serve's
//! `QueueApprover` and the cron approver refuse a call a `!pattern` matches
//! instead of parking it for a remote allow, at every care level. And the
//! `internal` trust preset allows no Write tool (#1545: `job_*` used to allow
//! `job_start`, which runs any command).

use serde_json::{json, Value};
use tole_cli::approvals::care::{Care, CareHandle};
use tole_cli::approvals::{ApprovalQueue, QueueApprover};
use tole_cli::trust::expand_trust;
use tole_core::approval::{pattern_verdict, Approver, PatternVerdict, ToolRequest, Verdict};
use tole_core::tool::Risk;

fn req<'a>(tool: &'a str, input: &'a Value) -> ToolRequest<'a> {
    ToolRequest {
        tool,
        risk: Risk::Write,
        input,
        description: format!("{tool} description"),
        target: None,
        summary: None,
    }
}

fn rm() -> Value {
    json!({ "command": "rm -rf data" })
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn serve_refuses_a_denied_call_and_never_queues_it() {
    for care in [Care::Configured, Care::AskFirst, Care::LookOnly] {
        let handle = CareHandle::new(care);
        let queue = ApprovalQueue::shared();
        let a = QueueApprover::new(
            strings(&["run_command", "!run_command:rm *"]),
            queue.clone(),
            "s-1",
            "/x".into(),
        )
        .with_care(handle);
        let input = rm();
        assert_eq!(a.decide(&req("run_command", &input)), Verdict::Deny);
        assert!(queue.list(None).is_empty(), "{care:?}: a deny was queued");
    }
}

#[test]
fn serve_still_queues_a_call_no_pattern_covers() {
    let queue = ApprovalQueue::shared();
    let a = QueueApprover::new(
        strings(&["!delete_file"]),
        queue.clone(),
        "s-1",
        "/x".into(),
    );
    let input = json!({ "path": "a.rs" });
    assert_eq!(a.decide(&req("write_file", &input)), Verdict::Deny);
    assert_eq!(queue.list(None).len(), 1, "a no-match call is parked");
}

/// Cron is behind `shell-tools` (the no-mcp profile builds without it).
#[cfg(feature = "shell-tools")]
mod cron_cases {
    use super::*;
    use tole_cli::cron;
    use tole_core::ledger::Job;

    fn job(allow: &[&str]) -> Job {
        serde_json::from_value(json!({
            "id": "j-1",
            "schedule": "@every 1h",
            "at": 0,
            "allow": allow,
        }))
        .unwrap()
    }

    #[test]
    fn cron_refuses_a_denied_call_from_the_job_or_the_profile_list() {
        let input = rm();
        let cases: [(&[&str], Option<&[&str]>); 3] = [
            (&["run_command", "!run_command:rm *"], None),
            (
                &["run_command", "!run_command:rm *"],
                Some(&["run_command"]),
            ),
            (
                &["run_command"],
                Some(&["run_command", "!run_command:rm *"]),
            ),
        ];
        for (job_allow, profile) in cases {
            let queue = ApprovalQueue::shared();
            let profile = profile.map(strings);
            let a = cron::agent::approver(
                &job(job_allow),
                profile.as_deref(),
                Some(&queue),
                "s-1",
                std::path::Path::new("/x"),
            );
            let refused = a.refused();
            assert_eq!(a.decide(&req("run_command", &input)), Verdict::Deny);
            assert!(queue.list(None).is_empty(), "{job_allow:?} {profile:?}");
            assert!(refused.load(std::sync::atomic::Ordering::SeqCst));
        }
    }

    #[test]
    fn cron_with_a_profile_still_parks_a_call_no_deny_matches() {
        let queue = ApprovalQueue::shared();
        let profile = strings(&["!delete_file"]);
        let a = cron::agent::approver(
            &job(&["write_file"]),
            Some(&profile),
            Some(&queue),
            "s-1",
            std::path::Path::new("/x"),
        );
        let input = json!({ "path": "a.rs" });
        assert_eq!(a.decide(&req("write_file", &input)), Verdict::Deny);
        assert_eq!(queue.list(None).len(), 1);
    }
}

#[test]
fn the_internal_preset_allows_no_write_capable_native_tool() {
    let patterns = expand_trust(&["internal".to_string()]).unwrap();
    let none = Value::Null;
    for tool in [
        "job_start",
        "run_command",
        "write_file",
        "edit_file",
        "gh",
        "git",
        "agent_start",
    ] {
        assert_eq!(
            pattern_verdict(&patterns, &req(tool, &none)),
            PatternVerdict::NoMatch,
            "internal allows {tool}"
        );
    }
    assert!(!patterns.iter().any(|p| p == "job_*"), "{patterns:?}");
}
