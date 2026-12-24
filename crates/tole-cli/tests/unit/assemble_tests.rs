//! Unit tests of `session::assemble` (moved out of the module).

use super::resolve_workspace_root;

#[test]
fn default_prompt_keeps_model_on_dedicated_file_tools() {
    let p = super::default_system_prompt();
    assert!(p.contains("prefer the dedicated tools"));
    #[cfg(feature = "shell-tools")]
    assert!(p.contains("run_command"));
}

#[test]
fn default_prompt_is_short() {
    // Prompt discipline: a few lines, not a constitution.
    assert!(super::default_system_prompt().chars().count() < 600);
}

#[test]
fn plan_mode_prompt_extends_the_incumbent_without_touching_it() {
    let plan = super::default_prompt_for(true);
    let base = super::default_system_prompt();
    // The incumbent text is untouched and still the prefix...
    assert!(plan.starts_with(base));
    // ...with the read-only instruction appended.
    assert!(plan.contains("PLAN MODE"));
    assert!(plan.contains("read-only"));
    // Non-plan default is byte-identical to the incumbent fn.
    assert_eq!(super::default_prompt_for(false), base);
}

#[test]
fn context_sections_append_date_and_cwd_without_mutating_the_mode_prompt() {
    let built = super::build_default_prompt(false);
    let mode = super::default_prompt_for(false);
    assert!(built.starts_with(&mode));
    assert!(built.contains("working directory "));
    assert!(built.contains("today is "));
    // Exactly ONE appended context line.
    assert_eq!(built.matches('\n').count(), mode.matches('\n').count() + 1);
    // Date shape YYYY-mm-dd (civil-from-days output).
    let tail = built
        .rsplit("today is ")
        .next()
        .unwrap()
        .trim_end_matches(" (UTC).");
    assert_eq!(tail.len(), 10);
    assert_eq!(tail.as_bytes()[4], b'-');
    assert_eq!(tail.as_bytes()[7], b'-');
    // Plan mode composes: context rides AFTER the plan sentence.
    let planned = super::build_default_prompt(true);
    assert!(planned.contains("PLAN MODE"));
    assert!(planned.rfind("Context:").unwrap() > planned.rfind("PLAN MODE").unwrap());
}

#[test]
fn review_section_only_when_both_cora_review_tools_are_registered() {
    use tole_core::tool::{Risk, Tool};
    struct Named(&'static str);
    impl Tool for Named {
        fn name(&self) -> &str {
            self.0
        }
        fn risk(&self) -> Risk {
            Risk::ReadOnly
        }
        fn execute(&self, _input: serde_json::Value) -> Result<serde_json::Value, String> {
            Ok(serde_json::Value::Null)
        }
    }
    let approver = || tole_core::approval::AllowlistApprover::allow_only(vec![]);
    let mut reg = tole_core::tool::ToolRegistry::with_approver(approver());
    assert_eq!(super::review_section(&reg), "");
    reg.register(Box::new(Named("mcp_cora_cora_review_prepare")))
        .unwrap();
    assert_eq!(super::review_section(&reg), "", "finalize missing");
    reg.register(Box::new(Named("mcp_cora_cora_review_finalize")))
        .unwrap();
    let section = super::review_section(&reg);
    assert!(section.contains("mcp_cora_cora_review_prepare"));
    assert!(section.contains("SAME diff"));
}

#[test]
fn server_session_prompt_composes_default_explicit_and_review() {
    use tole_core::tool::{Risk, Tool};
    struct Named(&'static str);
    impl Tool for Named {
        fn name(&self) -> &str {
            self.0
        }
        fn risk(&self) -> Risk {
            Risk::ReadOnly
        }
        fn execute(&self, _input: serde_json::Value) -> Result<serde_json::Value, String> {
            Ok(serde_json::Value::Null)
        }
    }
    let ws = std::path::Path::new("/some/ws");
    let mut reg = tole_core::tool::ToolRegistry::with_approver(
        tole_core::approval::AllowlistApprover::allow_only(vec![]),
    );
    let d = super::server_session_prompt(None, false, ws, &reg);
    assert!(d.starts_with(super::default_system_prompt()));
    assert!(d.contains("Context: working directory /some/ws; today is "));
    assert!(!d.contains("# Code review"));
    let e = super::server_session_prompt(Some("mine".into()), false, ws, &reg);
    assert_eq!(e, "mine");
    // The plan-mode sentence, as on the CLI.
    assert!(super::server_session_prompt(None, true, ws, &reg).contains("PLAN MODE"));
    reg.register(Box::new(Named("mcp_cora_cora_review_prepare")))
        .unwrap();
    assert!(!super::server_session_prompt(None, false, ws, &reg).contains("# Code review"));
    reg.register(Box::new(Named("mcp_cora_cora_review_finalize")))
        .unwrap();
    assert!(
        super::server_session_prompt(None, false, ws, &reg).ends_with(super::CORA_REVIEW_SECTION)
    );
    assert_eq!(
        super::server_session_prompt(Some("mine".into()), false, ws, &reg),
        format!("mine{}", super::CORA_REVIEW_SECTION)
    );
}

#[test]
fn civil_from_days_matches_known_dates() {
    // Day 0 = 1970-01-01; leap-year boundary (2024-01-01) and a
    // mid-2026 date (computed, not guessed).
    assert_eq!(super::civil_from_days(0), "1970-01-01");
    assert_eq!(super::civil_from_days(19_723), "2024-01-01");
    assert_eq!(super::civil_from_days(20_646), "2026-07-12");
}

// The workspace root.

#[test]
fn workspace_valid_dir_canonicalized() {
    let dir = crate::test_dir::TestDir::new("tole-ws");
    let ws = dir.to_path_buf().into_os_string().into_string().unwrap();
    let resolved = resolve_workspace_root(Some(&ws)).unwrap();
    assert_eq!(resolved, dir.canonicalize().unwrap());
}

#[test]
fn workspace_missing_dir_rejected() {
    let err = resolve_workspace_root(Some(&"/nonexistent/tole/ws".to_string()));
    assert!(err.is_err());
}

#[test]
fn workspace_file_rejected() {
    let d = crate::test_dir::TestDir::new("tole-ws-file");
    let f = d.join("file");
    std::fs::write(&f, "x").unwrap();
    let ws = f.into_os_string().into_string().unwrap();
    let err = resolve_workspace_root(Some(&ws));
    assert!(err.is_err());
}

#[test]
fn workspace_none_falls_back_to_cwd() {
    let resolved = resolve_workspace_root(None).unwrap();
    assert_eq!(resolved, std::env::current_dir().unwrap());
}
