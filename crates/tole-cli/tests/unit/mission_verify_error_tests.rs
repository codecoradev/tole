/// #536: the mission prompt names the cora review flow exactly when both
/// review tools are registered, and keeps the completion contract.
#[test]
fn fresh_mission_prompt_names_the_review_flow_only_when_the_tools_are_attached() {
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
    let mut reg =
        ToolRegistry::with_approver(tole_core::approval::AllowlistApprover::allow_only(vec![]));
    let none = fresh_mission_prompt("ship it", Some("cargo test"), &reg, None);
    assert!(!none.contains("Code review"), "{none}");
    assert!(none.contains(MISSION_COMPLETE_MARKER), "{none}");
    // #1473: plan updates ride with their calls; a reply without one ends the turn.
    assert!(
        none.contains(
            "Send a todo_write update in the same response as the tool calls it goes with"
        ),
        "{none}"
    );
    assert!(
        none.contains("A reply with no tool call ends the turn"),
        "{none}"
    );
    assert_eq!(
        tole_cli::mission_goal::recover("m1", Some(&none)).unwrap(),
        "ship it"
    );

    reg.register(Box::new(Named("mcp_cora_cora_review_prepare")))
        .unwrap();
    let half = fresh_mission_prompt("ship it", None, &reg, None);
    assert!(!half.contains("Code review"), "finalize missing: {half}");

    reg.register(Box::new(Named("mcp_cora_cora_review_finalize")))
        .unwrap();
    let both = fresh_mission_prompt("ship it", Some("cargo test"), &reg, None);
    assert!(both.contains("mcp_cora_cora_review_prepare"), "{both}");
    assert!(both.contains("should_block"), "{both}");
    assert!(both.contains("review the change you made"), "{both}");
    // The review text comes AFTER the contract, so it cannot displace it.
    assert!(both.contains("ship it") && both.contains(MISSION_COMPLETE_MARKER));
    assert!(both.rfind("# Code review").unwrap() > both.find("MISSION MODE").unwrap());

    // #584: a persona replaces the default base prompt; the contract follows.
    let p = fresh_mission_prompt("ship it", None, &reg, Some("You are the coder."));
    assert!(p.starts_with("You are the coder."), "{p}");
    assert!(!p.contains(&crate::default_prompt_for(false)));
    assert!(p.contains("MISSION MODE") && p.contains(MISSION_COMPLETE_MARKER));

    // #1519: receipts are asked for only where `verify_quote` is registered, as
    // one more rule; the goal is still read back and the rest is unchanged.
    let rule = "`[quote | URL]`";
    assert!(!none.contains(rule) && !both.contains(rule));
    let verify = Some("cargo test");
    reg.register(Box::new(Named("verify_quote"))).unwrap();
    let cited = fresh_mission_prompt("ship it", verify, &reg, None);
    let added = tole_cli::mission_goal::receipt_rule(&reg);
    assert!(
        added.contains(rule) && added.len() <= 140,
        "{}",
        added.len()
    );
    assert_eq!(cited.replacen(added, "", 1), both);
    assert!(cited.find(rule).unwrap() < cited.find("# Code review").unwrap());
    assert_eq!(
        tole_cli::mission_goal::recover("m1", Some(&cited)).unwrap(),
        "ship it"
    );
}

use super::verify::verify_run_error;
use super::*;
use std::time::Duration;

#[test]
fn a_spawn_failure_is_not_reported_as_a_timeout() {
    let e = verify_run_error(
        "failed to spawn subprocess (is it on PATH?): No such file or directory",
        Duration::from_secs(300),
    );
    assert!(e.contains("failed to spawn subprocess"), "{e}");
    assert!(!e.contains("timed out"), "{e}");
    assert!(e.contains("--verify-timeout is 300s"), "{e}");
}

/// cora 0.19 scan: the mission prompt pinned in the session header must
/// reach the wire, on a fresh run and after reopening on `--resume`.
#[test]
fn mission_provider_sends_the_pinned_system_prompt_on_resume() {
    use tole_core::openai::{OpenAiConfig, OpenAiProvider};
    let d = crate::test_dir::TestDir::new("tole-mission-sys");
    let sys = format!("base{}", mission_prompt("ship it", None));
    let cfg = || OpenAiConfig::new("https://x/v1", "m", "k");
    // One handle at a time: a writable open holds the session lock, so
    // drop it before the next iteration reopens the file (#488).
    for reopen in [false, true] {
        let body = {
            let storage = if reopen {
                JsonlStorage::open(d.join("m1.jsonl")).unwrap()
            } else {
                JsonlStorage::create_with(&d, "m1", None, Some(&sys)).unwrap()
            };
            tole_cli::turn_runner::configure_provider(
                OpenAiProvider::new(cfg()),
                vec![],
                storage.system_prompt(),
                None,
            )
            .request_body(&[])
        };
        let first = &body["messages"][0];
        assert_eq!(first["role"], json!("system"), "{body}");
        assert!(
            first["content"]
                .as_str()
                .unwrap()
                .contains(MISSION_COMPLETE_MARKER),
            "{body}"
        );
    }
}

#[test]
fn resume_id_must_be_a_plain_session_stem() {
    let id = tole_cli::session_host::new_session_id("mission");
    assert!(validate_session_id(&id).is_ok(), "{id}");
    for bad in ["", "../x", "a/b", "a\\b", "..", "x.jsonl", "/etc/passwd"] {
        assert!(validate_session_id(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn huge_max_minutes_is_capped_not_wrapped() {
    let d = max_minutes_duration(u64::MAX);
    assert_eq!(d.as_secs(), MAX_MINUTES_CAP * 60);
    // Instant arithmetic must not overflow either.
    let _ = std::time::Instant::now() + d;
    assert_eq!(max_minutes_duration(2).as_secs(), 120);
}

#[test]
fn a_real_timeout_still_says_so() {
    let Verify::Failed(e) = run_verify("sleep 5", Duration::from_secs(1)) else {
        panic!("a timeout is a failure the model sees, not a pass or a refusal");
    };
    assert!(e.contains("timed out after 1s"), "{e}");
}

#[test]
fn exit_status_decides_pass_or_fail_with_the_output_tail() {
    let t = Duration::from_secs(20);
    assert_eq!(run_verify("exit 0", t), Verify::Passed);
    let Verify::Failed(e) = run_verify("echo boom; exit 3", t) else {
        panic!("a non-zero exit is a failure");
    };
    assert!(
        e.starts_with("verify FAILED (exit 3):") && e.contains("boom"),
        "{e}"
    );
}
