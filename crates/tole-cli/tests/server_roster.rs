//! The tool roster and the pinned prompt of a server session, through the
//! session host (#420, #945, #994). Moved from `session/host.rs` (module
//! `roster_tests`, same test names) to keep that file under the size guard;
//! only the paths and the entrypoint's start-up calls differ, and the plan-mode
//! check also names `delegate` and `discuss`.

mod common;
use common::TestDir;
use tole_cli::session_host::{open_session, open_session_with, SessionOverrides, SessionState};
use tole_core::approval::AllowlistApprover;
use tole_core::storage::Storage;
use tole_core::tool::Risk;

/// What the entrypoint (`tole serve`, `tole acp`) installs before a session
/// opens.
fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // The discussion tools need a provider configuration.
        std::env::set_var("TOLE_BASE_URL", "http://127.0.0.1:9/v1");
        std::env::set_var("TOLE_MODEL", "m");
        std::env::set_var("TOLE_API_KEY", "sk-test-roster");
        std::env::remove_var("TOLE_AGENT_DEPTH");
        std::env::remove_var("TOLE_DELEGATION_LOG");
        tole_cli::session_host::set_server_skills(
            tole_cli::session::assemble::ServerSkills::new(vec![], true).unwrap(),
        );
        tole_cli::session::owner_mcp::set(vec![]).unwrap();
        // A data dir makes the delegation host exist (without one a session has
        // no `delegate` at all, so an absence check would prove nothing). A
        // roster creates nothing in it, so the path is never made.
        tole_cli::session::owner_delegation::set(tole_cli::delegate::Setup {
            data_dir: Some(std::env::temp_dir().join("tole-roster-never-created")),
            ..Default::default()
        });
    });
}

fn open(tag: &str, plan_mode: bool) -> (SessionState, TestDir) {
    init();
    let ws = TestDir::new(&format!("tole-sh-roster-{tag}"));
    let state = open_session(
        "s-roster",
        ws.to_str().unwrap(),
        false,
        plan_mode,
        AllowlistApprover::allow_only(vec![]),
        None,
        Some(&ws.join("sessions")),
        Vec::new(),
        Vec::new(),
        tole_core::cancel::CancelToken::default(),
        None,
    )
    .unwrap();
    (state, ws)
}

/// #420: server sessions build their tools through the shared roster —
/// the same rules as the CLI (verify_package present; delete_file absent
/// behind a non-interactive approver; plan mode leaves ReadOnly only).
#[test]
fn server_sessions_use_the_shared_roster() {
    let (s, _ws) = open("full", false);
    assert!(s.registry.get("verify_package").is_some());
    assert!(s.registry.get("write_file").is_some());
    assert!(s.registry.get("todo_write").is_some());
    assert!(s.registry.get("delete_file").is_none());
    // Present here, so their absence in plan mode below is a fact about plan mode.
    for name in [
        "delegate",
        "delegate_poll",
        "discuss",
        "discuss_status",
        "discuss_stop",
    ] {
        assert!(s.registry.get(name).is_some(), "{name} missing");
    }

    let (p, _ws2) = open("plan", true);
    assert!(p.registry.get("read_file").is_some());
    assert!(p.registry.get("todo_read").is_some());
    // #1354: a server session searches its own ledger, plan mode or not.
    assert!(p.registry.get("search_history").is_some());
    assert!(s.registry.get("search_history").is_some());
    for name in [
        "write_file",
        "run_command",
        "agent_start",
        "todo_write",
        "delegate",
        "discuss",
    ] {
        assert!(p.registry.get(name).is_none(), "{name} in plan mode");
    }
    assert!(p
        .registry
        .specs()
        .iter()
        .filter_map(|s| s["function"]["name"].as_str().or(s["name"].as_str()))
        .all(|n| p.registry.get(n).map(|t| t.risk()) == Some(Risk::ReadOnly)));
}

/// The prompt in the session file's header (the session holds the file lock).
fn pinned(s: &SessionState) -> Option<String> {
    s.storage
        .lock()
        .unwrap()
        .system_prompt()
        .map(str::to_string)
}

fn without_context(p: &str) -> String {
    p.lines()
        .filter(|l| !l.starts_with("Context: working directory "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// #945: a server session with no explicit prompt pins the CLI's default
/// prompt (modulo the context line, which names the SESSION workspace).
#[test]
fn server_session_pins_the_cli_default_prompt_with_its_own_workspace() {
    let (s, ws) = open("prompt", false);
    let p = s.system_prompt.clone().expect("a default prompt");
    assert_eq!(
        without_context(&p),
        without_context(&tole_cli::session::assemble::build_default_prompt(false))
    );
    let canon = ws.canonicalize().unwrap();
    assert!(
        p.contains(&format!("Context: working directory {};", canon.display())),
        "{p}"
    );
    assert_ne!(
        Some(canon),
        std::env::current_dir().ok(),
        "the test needs a workspace that is not the process cwd"
    );
    // Pinned in the header, byte for byte.
    assert_eq!(pinned(&s), Some(p));
}

#[test]
fn server_session_plan_mode_prompt_carries_the_plan_sentence() {
    let (s, _ws) = open("prompt-plan", true);
    let p = s.system_prompt.unwrap();
    assert!(p.contains("PLAN MODE"));
    assert_eq!(
        without_context(&p),
        without_context(&tole_cli::session::assemble::build_default_prompt(true))
    );
}

#[test]
fn an_explicit_prompt_wins_over_the_default() {
    init();
    let ws = TestDir::new("tole-sh-prompt-explicit");
    let s = open_session_with(
        "s-explicit",
        ws.to_str().unwrap(),
        false,
        false,
        AllowlistApprover::allow_only(vec![]),
        None,
        Some(&ws.join("sessions")),
        Vec::new(),
        Vec::new(),
        tole_core::cancel::CancelToken::default(),
        None,
        SessionOverrides {
            system_prompt: Some("You are a pirate.".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(s.system_prompt.as_deref(), Some("You are a pirate."));
    assert_eq!(pinned(&s).as_deref(), Some("You are a pirate."));
}

/// Append-only (#945): a session created before the default prompt
/// existed has none pinned, and resuming it must not add one.
#[test]
fn resume_keeps_the_stored_prompt_and_adds_none_to_an_old_session() {
    init();
    let ws = TestDir::new("tole-sh-prompt-resume");
    let dir = ws.join("sessions");
    std::fs::create_dir_all(&dir).unwrap();
    // Old style: no pinned prompt in the header.
    tole_core::storage::JsonlStorage::create(&dir, "s-old", None).unwrap();
    // And one with a prompt pinned by an earlier version.
    tole_core::storage::JsonlStorage::create_named(
        &dir,
        "s-pinned",
        None,
        Some("old pinned"),
        None,
    )
    .unwrap();
    for (id, want) in [("s-old", None), ("s-pinned", Some("old pinned"))] {
        let s = open_session(
            id,
            ws.to_str().unwrap(),
            true,
            false,
            AllowlistApprover::allow_only(vec![]),
            None,
            Some(&dir),
            Vec::new(),
            Vec::new(),
            tole_core::cancel::CancelToken::default(),
            None,
        )
        .unwrap();
        assert_eq!(s.system_prompt.as_deref(), want, "{id}");
        assert_eq!(pinned(&s).as_deref(), want, "{id} header");
    }
}
