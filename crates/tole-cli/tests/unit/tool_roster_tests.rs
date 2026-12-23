use super::*;
use tole_core::approval::{AllowlistApprover, ToolRequest, Verdict};
use tole_core::tool::Risk;

/// Stands in for a human-backed approver (ACP editor, stdio prompt).
struct Human;
impl Approver for Human {
    fn decide(&self, _req: &ToolRequest<'_>) -> Verdict {
        Verdict::Deny
    }
    fn interactive(&self) -> bool {
        true
    }
}

use crate::test_dir::TestDir;
fn workspace(tag: &str) -> TestDir {
    TestDir::new(&format!("tole-roster-{tag}"))
}

fn names(reg: &ToolRegistry) -> Vec<String> {
    reg.specs()
        .iter()
        .filter_map(|s| s["function"]["name"].as_str().or(s["name"].as_str()))
        .map(str::to_string)
        .collect()
}

#[test]
fn destructive_only_behind_an_interactive_approver() {
    let ws = workspace("destructive");
    let human = build(Human, Roster::new(ws.to_path_buf())).unwrap();
    assert!(human.get("delete_file").is_some());
    let server = build(
        AllowlistApprover::allow_only(vec![]),
        Roster::new(ws.to_path_buf()),
    )
    .unwrap();
    assert!(server.get("delete_file").is_none());
    assert!(server.get("write_file").is_some());
}

/// #704: a plan-mode delegated child (a discussion participant) keeps
/// its one report tool and no other Write tool; without a report path
/// plan mode keeps read-only tools only.
#[test]
fn plan_mode_keeps_only_the_report_tool_of_a_delegated_child() {
    let ws = workspace("plan-report");
    let none = |_: &str| None::<String>;
    let with = |k: &str| {
        (k == tole_core::child_env::DELEGATION_REPORT)
            .then(|| "/tmp/agents/a/report.json".to_string())
    };
    for (env, report) in [
        (&none as &dyn Fn(&str) -> Option<String>, false),
        (&with, true),
    ] {
        let mut reg = build(Human, Roster::new(ws.to_path_buf())).unwrap();
        assert!(reg.get("write_file").is_some());
        keep_read_only(&mut reg, env).unwrap();
        assert_eq!(reg.get("delegate_report").is_some(), report);
        for name in names(&reg) {
            let risk = reg.get(&name).unwrap().risk();
            assert!(
                risk == Risk::ReadOnly || name == "delegate_report",
                "{name} is {risk:?} in plan mode"
            );
        }
    }
}

/// #1039: a participant whose owner allowed it a connected tool keeps
/// that Write tool and nothing else that writes or runs a program; its
/// ReadOnly tools (files, search) stay. Without the allowance nothing
/// changes.
#[test]
fn plan_mode_keeps_only_the_named_connected_tools_of_a_participant() {
    struct Mcp(&'static str);
    impl Tool for Mcp {
        fn name(&self) -> &str {
            self.0
        }
        fn risk(&self) -> Risk {
            Risk::Write
        }
        fn execute(&self, _: serde_json::Value) -> Result<serde_json::Value, String> {
            Ok(serde_json::json!({}))
        }
    }
    let ws = workspace("plan-scope");
    let env = |tools: Option<&'static str>| {
        move |k: &str| match (k, tools) {
            ("TOLE_DISCUSSION_PARTICIPANT", _) => Some("1".to_string()),
            ("TOLE_DISCUSSION_ID", Some(_)) => Some("d-1".to_string()),
            ("TOLE_DISCUSSION_TOOLS", Some(t)) => Some(t.to_string()),
            _ => None,
        }
    };
    for (tools, kept) in [
        (Some("mcp_nginjen_search"), true),
        (Some("mcp_other_search"), false),
        (None, false),
    ] {
        let mut reg = build(Human, Roster::new(ws.to_path_buf())).unwrap();
        add(&mut reg, Box::new(Mcp("mcp_nginjen_search"))).unwrap();
        keep_read_only(&mut reg, &env(tools)).unwrap();
        assert_eq!(reg.get("mcp_nginjen_search").is_some(), kept, "{tools:?}");
        assert!(reg.get("read_file").is_some());
        for gone in ["write_file", "edit_file", "run_command", "delete_file"] {
            assert!(reg.get(gone).is_none(), "{gone} survived plan mode");
        }
        for name in names(&reg) {
            let risk = reg.get(&name).unwrap().risk();
            assert!(
                risk == Risk::ReadOnly || name == "mcp_nginjen_search",
                "{name} is {risk:?}"
            );
        }
    }
}

#[test]
fn plan_mode_leaves_only_read_only_tools() {
    let ws = workspace("plan");
    let mut roster = Roster::new(ws.to_path_buf());
    roster.plan_mode = true;
    roster.agents = Some(AgentTools::default());
    let reg = build(Human, roster).unwrap();
    let tools = names(&reg);
    assert!(!tools.is_empty());
    for name in &tools {
        let risk = reg.get(name).unwrap().risk();
        assert_eq!(risk, Risk::ReadOnly, "{name} is {risk:?} in plan mode");
    }
    assert!(reg.get("read_file").is_some());
    assert!(reg.get("agent_start").is_none());
}

#[test]
fn agent_tools_only_when_the_face_allows_children() {
    let ws = workspace("agents");
    let none = build(Human, Roster::new(ws.to_path_buf())).unwrap();
    assert!(none.get("agent_start").is_none());
    let mut roster = Roster::new(ws.to_path_buf());
    roster.agents = Some(AgentTools::default());
    let parent = build(Human, roster).unwrap();
    // A test process is never a child (no TOLE_AGENT_DEPTH).
    assert!(parent.get("agent_start").is_some());
    assert!(parent.get("agent_poll").is_some());
}

/// #588: the discussion tools exist exactly where `delegate` does (and
/// with a provider to run on), never with the classic agent tools or none.
#[test]
fn discussion_tools_come_only_with_delegate_and_a_provider() {
    let ws = workspace("discuss-roster");
    let all = ["discuss", "discuss_status", "discuss_stop"];
    for roster in [Roster::new(ws.to_path_buf()), {
        let mut r = Roster::new(ws.to_path_buf());
        r.agents = Some(AgentTools::default());
        r
    }] {
        let reg = build(Human, roster).unwrap();
        assert!(all.iter().all(|t| reg.get(t).is_none()));
    }
    let mut roster = Roster::new(ws.to_path_buf());
    roster.agents = Some(AgentTools {
        delegation: Some(crate::delegate::Setup {
            data_dir: Some(ws.join("data")),
            ..Default::default()
        }),
        ..AgentTools::default()
    });
    let reg = build(Human, roster).unwrap();
    assert!(reg.get("delegate").is_some());
    let provider = crate::config_apply::provider_config().is_some();
    assert!(all.iter().all(|t| reg.get(t).is_some() == provider));
    // Plan mode registers no agent tools at all, so no discussion.
    let mut plan = Roster::new(ws.to_path_buf());
    plan.agents = Some(AgentTools {
        delegation: Some(crate::delegate::Setup::default()),
        ..AgentTools::default()
    });
    plan.plan_mode = true;
    let reg = build(Human, plan).unwrap();
    assert!(all.iter().all(|t| reg.get(t).is_none()));
}

/// #714: the agent-level approval tools come with `delegate`, in `chain`
/// mode, for a level whose allow list grants them; never in `off` or
/// `owner` mode, without the grant, or in plan mode.
#[test]
fn approval_tools_come_only_in_chain_mode_with_a_grant() {
    let ws = workspace("decide-roster");
    let build_with = |mode: &str, allows: &[&str], plan: bool| {
        let cfg = crate::config::parse(
            &format!("[delegation]\napprovals = \"{mode}\"\n"),
            std::path::Path::new("u.toml"),
        )
        .unwrap();
        let mut roster = Roster::new(ws.to_path_buf());
        roster.agents = Some(AgentTools {
            parent_allows: allows.iter().map(|s| s.to_string()).collect(),
            delegation: Some(crate::delegate::Setup {
                cfg,
                data_dir: Some(ws.join("data")),
                ..Default::default()
            }),
            ..AgentTools::default()
        });
        roster.plan_mode = plan;
        build(Human, roster).unwrap()
    };
    let both = |reg: &ToolRegistry| {
        (
            reg.get("delegate_pending").map(|t| t.risk()),
            reg.get("delegate_decide").map(|t| t.risk()),
        )
    };
    let reg = build_with("chain", &["delegate_decide"], false);
    assert!(reg.get("delegate").is_some());
    assert_eq!(both(&reg), (Some(Risk::ReadOnly), Some(Risk::Write)));
    for (mode, allows) in [
        ("off", &["delegate_decide"][..]),
        ("owner", &["delegate_decide"][..]),
        ("chain", &[][..]),
        ("chain", &["write_file"][..]),
    ] {
        let reg = build_with(mode, allows, false);
        assert!(reg.get("delegate").is_some(), "{mode}");
        assert_eq!(both(&reg), (None, None), "{mode} {allows:?}");
    }
    assert_eq!(
        both(&build_with("chain", &["delegate_decide"], true)),
        (None, None)
    );
}

/// #581: `cron_create` is a session face's tool. A cron run (no
/// agents) and a plan-mode session never have it.
#[cfg(feature = "shell-tools")]
#[test]
fn cron_create_only_where_a_face_allows_agents() {
    let ws = workspace("cron-create");
    assert!(build(Human, Roster::new(ws.to_path_buf()))
        .unwrap()
        .get("cron_create")
        .is_none());
    let mut roster = Roster::new(ws.to_path_buf());
    roster.agents = Some(AgentTools::default());
    assert!(build(Human, roster).unwrap().get("cron_create").is_some());
    let mut plan = Roster::new(ws.to_path_buf());
    plan.agents = Some(AgentTools::default());
    plan.plan_mode = true;
    assert!(build(Human, plan).unwrap().get("cron_create").is_none());
}

/// #684: a workspace that holds the tole data dir (tole started in
/// `~`) gets no mutating file tools, in any session kind; reads stay.
/// A project directory keeps them.
#[test]
fn data_dir_in_the_workspace_removes_the_file_writers() {
    let home = workspace("home-jail");
    let data = home.join(".codecora").join("tole");
    std::fs::create_dir_all(&data).unwrap();
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let with = |ws: &std::path::Path, agents: bool| {
        let mut r = Roster::new(ws.to_path_buf());
        if agents {
            r.agents = Some(AgentTools::default());
        }
        build_with_data_dir(Human, r, Some(data.clone())).unwrap()
    };
    let (in_home, in_home_session) = (with(&home, false), with(&home, true));
    let in_project = with(&project, false);
    for reg in [&in_home, &in_home_session] {
        for w in ["write_file", "edit_file", "delete_file"] {
            assert!(reg.get(w).is_none(), "{w} must be absent in the home jail");
        }
        assert!(reg.get("read_file").is_some());
    }
    for w in ["write_file", "edit_file", "delete_file"] {
        assert!(in_project.get(w).is_some(), "{w} stays in a project jail");
    }
}

#[test]
fn binary_available_requires_an_executable() {
    let ws = workspace("bin");
    let plain = ws.join("not-exec");
    std::fs::write(&plain, "x").unwrap();
    assert!(!binary_available(plain.to_str().unwrap()));
    assert!(!binary_available("tole-no-such-binary-xyz"));
}

#[test]
fn probe_notices_are_off_unless_verbose() {
    let env = |v: Option<&'static str>| {
        move |k: &str| (k == VERBOSE_ENV).then_some(v).flatten().map(String::from)
    };
    assert!(!verbose(&env(None)));
    assert!(!verbose(&env(Some("0"))));
    assert!(!verbose(&env(Some(""))));
    assert!(verbose(&env(Some("1"))));
    assert!(verbose(&env(Some(" true "))));
}
