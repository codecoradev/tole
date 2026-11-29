//! #137: session_tools unit tests — multi-session routing semantics
//! without an LLM (CI-safe).

mod common;
use common::TestDir;
use serde_json::json;
use std::sync::Arc;
use tole_cli::session_tools::SessionToolState;
use tole_core::tool::Tool;

fn ws(tag: &str) -> TestDir {
    // The entrypoint fixes the skills choice before a session opens (#945).
    tole_cli::session_host::set_server_skills(
        tole_cli::session::assemble::ServerSkills::new(vec![], true).unwrap(),
    );
    tole_cli::session::owner_mcp::set(vec![]).unwrap();
    tole_cli::session::owner_delegation::set(Default::default());
    let d = TestDir::new(&format!("tole-sess-tools-{tag}"));
    std::fs::create_dir_all(d.join("a")).unwrap();
    std::fs::create_dir_all(d.join("b")).unwrap();
    std::fs::write(d.join("a/note.txt"), "ALPHA").unwrap();
    std::fs::write(d.join("b/note.txt"), "BETA").unwrap();
    d
}

fn tool_by_name<'a>(tools: &'a [Box<dyn Tool>], name: &str) -> &'a dyn Tool {
    tools
        .iter()
        .find(|t| t.name() == name)
        .unwrap_or_else(|| panic!("tool {name} not found"))
        .as_ref()
}

#[test]
fn new_list_status_roundtrip() {
    let dir = ws("roundtrip");
    let state = SessionToolState::new(
        vec![],
        false,
        None,
        std::path::PathBuf::from(&dir),
        None,
        vec![],
    );
    let tools = state.tools();

    let a = std::path::Path::new(&dir).join("a");
    let b = std::path::Path::new(&dir).join("b");

    let out = tool_by_name(&tools, "tole_session_new")
        .execute(json!({"cwd": a.to_string_lossy()}))
        .unwrap();
    let sid_a = out["session_id"].as_str().unwrap().to_string();
    let out = tool_by_name(&tools, "tole_session_new")
        .execute(json!({"cwd": b.to_string_lossy()}))
        .unwrap();
    let sid_b = out["session_id"].as_str().unwrap().to_string();
    assert_ne!(sid_a, sid_b, "session ids must be unique");

    let listed = tool_by_name(&tools, "tole_session_list")
        .execute(json!({}))
        .unwrap();
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 2);

    let st = tool_by_name(&tools, "tole_session_status")
        .execute(json!({"session_id": sid_a}))
        .unwrap();
    assert_eq!(st["busy"], json!(false));
    // #211: additive usage report object (fresh session: no steps).
    assert_eq!(st["usage_report"]["steps"], json!(0), "{st}");
    assert_eq!(st["usage_report"]["wire"], json!(null), "{st}");
}

#[test]
fn resolver_routes_to_session_jail() {
    let dir = ws("jail");
    let state = SessionToolState::new(
        vec![],
        false,
        None,
        std::path::PathBuf::from(&dir),
        None,
        vec![],
    );
    let tools = state.tools();
    let a = std::path::Path::new(&dir).join("a");
    let b = std::path::Path::new(&dir).join("b");

    let sid_a = tool_by_name(&tools, "tole_session_new")
        .execute(json!({"cwd": a.to_string_lossy()}))
        .unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let sid_b = tool_by_name(&tools, "tole_session_new")
        .execute(json!({"cwd": b.to_string_lossy()}))
        .unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // The resolver (as wired in mcp_http): session_id → that session's
    // registry; read_file there sees THAT session's jail.
    let sessions = Arc::clone(&state.sessions);
    let resolve = |sid: &str| -> Option<std::sync::Arc<tole_core::tool::ToolRegistry>> {
        tole_cli::session_host::lock_sessions(&sessions)
            .get(sid)
            .map(|st| Arc::clone(&st.registry))
    };

    let read = |sid: &str| {
        let reg = resolve(sid).unwrap();
        let out = reg
            .get("read_file")
            .unwrap()
            .execute(json!({"path": "note.txt"}))
            .unwrap();
        out["content"].as_str().unwrap().trim().to_string()
    };
    assert_eq!(read(&sid_a), "ALPHA");
    assert_eq!(read(&sid_b), "BETA");
}

#[test]
fn unknown_session_is_a_clear_error() {
    let root = ws("unknown-sid");
    let state = SessionToolState::new(vec![], false, None, root.to_path_buf(), None, vec![]);
    let tools = state.tools();
    let err = tool_by_name(&tools, "tole_session_status")
        .execute(json!({"session_id": "nope"}))
        .unwrap_err();
    assert!(err.contains("unknown session"), "{err}");
}

/// An explicit sessions-dir override relocates the durable JSONL
/// (2026-10-05 fix): the default per-session-cwd layout stays, but
/// `--sessions-dir` must be honored by the multi-session host.
#[test]
fn sessions_dir_override_relocates_the_jsonl() {
    let dir = ws("sdir-override");
    let store = TestDir::new("tole-sess-store");
    let state = SessionToolState::new(
        vec![],
        false,
        None,
        std::path::PathBuf::from(&dir),
        Some(store.to_path_buf()),
        vec![],
    );
    let tools = state.tools();
    let a = std::path::Path::new(&dir).join("a");
    let out = tool_by_name(&tools, "tole_session_new")
        .execute(json!({"cwd": a.to_string_lossy()}))
        .unwrap();
    let sid = out["session_id"].as_str().unwrap();
    let jsonl = store.join(format!("{sid}.jsonl"));
    assert!(jsonl.is_file(), "JSONL must land in the override dir");
    let per_cwd = a.join(".tole/sessions").join(format!("{sid}.jsonl"));
    assert!(!per_cwd.exists(), "default per-cwd path must stay empty");
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_dir_all(&dir);
}

/// #178 MCP face: `tole_session_cancel` exists alongside prompt, sets
/// the session's cancel token (observable via status/turn behavior),
/// resolves the implicit single session, and errors on unknown ids.
#[test]
fn session_cancel_tool_sets_token_and_resolves_implicit_session() {
    let dir = ws("cancel-tool");
    let state = SessionToolState::new(
        vec![],
        false,
        None,
        std::path::PathBuf::from(&dir),
        None,
        vec![],
    );
    let tools = state.tools();

    // Unknown id: clear error.
    let err = tool_by_name(&tools, "tole_session_cancel")
        .execute(json!({"session_id": "nope"}))
        .unwrap_err();
    assert!(err.contains("unknown session"), "{err}");

    // One open session: implicit resolution works.
    let a = std::path::Path::new(&dir).join("a");
    let sid = tool_by_name(&tools, "tole_session_new")
        .execute(json!({"cwd": a.to_string_lossy()}))
        .unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Grab the live token handle (same Arc the session state owns) to
    // prove the tool flipped THE session's flag.
    let token = {
        let sessions = tole_cli::session_host::lock_sessions(&state.sessions);
        sessions.get(&sid).unwrap().cancel.clone()
    };
    assert!(!token.is_cancelled());
    let out = tool_by_name(&tools, "tole_session_cancel")
        .execute(json!({"reason": "test"}))
        .unwrap();
    assert_eq!(out["cancelled"], json!(true));
    assert_eq!(out["session_id"], json!(sid));
    assert!(token.is_cancelled(), "the session's token must be set");

    // A fresh session claims busy + wipes the stale flag (the same
    // contract run_session_turn relies on) — cancel then re-prompt is
    // safe.
    let fresh = tole_cli::session_host::lock_sessions(&state.sessions);
    let st = fresh.get(&sid).unwrap();
    let _guard = st.busy.lock().unwrap();
    st.cancel.reset();
    assert!(!token.is_cancelled());
}

#[cfg(unix)]
#[test]
fn session_is_rooted_at_the_canonical_cwd_the_jail_check_validated() {
    let dir = ws("canon");
    // A symlink INSIDE the workspace root pointing at another inside dir:
    // the jail check validates the canonical target, so the session must
    // be rooted there and not at the raw (re-resolvable) spelling.
    std::os::unix::fs::symlink(dir.join("a"), dir.join("link")).unwrap();
    let state = SessionToolState::new(
        vec![],
        false,
        None,
        std::path::PathBuf::from(&dir),
        None,
        vec![],
    );
    let tools = state.tools();
    let out = tool_by_name(&tools, "tole_session_new")
        .execute(json!({"cwd": dir.join("link").to_string_lossy()}))
        .unwrap();
    let want = dir.join("a").canonicalize().unwrap();
    assert_eq!(
        std::path::Path::new(out["workspace"].as_str().unwrap()),
        want.as_path()
    );
}

/// #377 MCP face: `tole_session_interrupt` queues a soft interrupt on the
/// session's turn handle only while a turn is running; idle, unknown,
/// blank and missing-text calls are clear errors.
#[test]
fn session_interrupt_tool_queues_only_for_a_running_turn() {
    let dir = ws("interrupt-tool");
    let state = SessionToolState::new(
        vec![],
        false,
        None,
        std::path::PathBuf::from(&dir),
        None,
        vec![],
    );
    let tools = state.tools();
    let tool = tool_by_name(&tools, "tole_session_interrupt");

    let err = tool
        .execute(json!({"session_id": "nope", "text": "x"}))
        .unwrap_err();
    assert!(err.contains("unknown session"), "{err}");

    let a = std::path::Path::new(&dir).join("a");
    let sid = tool_by_name(&tools, "tole_session_new")
        .execute(json!({"cwd": a.to_string_lossy()}))
        .unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let (token, busy) = {
        let sessions = tole_cli::session_host::lock_sessions(&state.sessions);
        let st = sessions.get(&sid).unwrap();
        (st.cancel.clone(), std::sync::Arc::clone(&st.busy))
    };

    // Idle: nothing to steer.
    let err = tool.execute(json!({"text": "x"})).unwrap_err();
    assert!(err.contains("no turn is running"), "{err}");
    assert!(token.interrupts().is_empty());

    // Missing / blank text.
    assert!(tool
        .execute(json!({}))
        .unwrap_err()
        .contains("missing 'text'"));
    *busy.lock().unwrap() = true;
    assert!(tool.execute(json!({"text": "  "})).is_err());
    assert!(token.interrupts().is_empty());

    // Running: queued on THE session's handle, implicit session resolved.
    let out = tool
        .execute(json!({"text": "switch to Y", "urgent": true}))
        .unwrap();
    assert_eq!(out["queued"], json!(true));
    assert_eq!(out["urgent"], json!(true));
    let q = token.interrupts().drain();
    assert_eq!(q.len(), 1);
    assert_eq!((q[0].text.as_str(), q[0].urgent), ("switch to Y", true));
    *busy.lock().unwrap() = false;
    let _ = std::fs::remove_dir_all(&dir);
}

/// #217 MCP face: `tole_session_detach` flags the session's turn handle
/// only while a turn is running (idle/unknown are clear errors), and a job
/// started through the session's registry nudges THE session's queue when
/// it exits.
#[test]
fn session_detach_tool_flags_only_a_running_turn_and_jobs_nudge_the_session() {
    let dir = ws("detach-tool");
    let state = SessionToolState::new(
        vec!["job_start".into()],
        false,
        None,
        std::path::PathBuf::from(&dir),
        None,
        vec![],
    );
    let tools = state.tools();
    let tool = tool_by_name(&tools, "tole_session_detach");

    let err = tool.execute(json!({"session_id": "nope"})).unwrap_err();
    assert!(err.contains("unknown session"), "{err}");

    let a = std::path::Path::new(&dir).join("a");
    let sid = tool_by_name(&tools, "tole_session_new")
        .execute(json!({"cwd": a.to_string_lossy()}))
        .unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let (token, busy, registry) = {
        let sessions = tole_cli::session_host::lock_sessions(&state.sessions);
        let st = sessions.get(&sid).unwrap();
        (
            st.cancel.clone(),
            std::sync::Arc::clone(&st.busy),
            std::sync::Arc::clone(&st.registry),
        )
    };

    // Idle: nothing to detach.
    let err = tool.execute(json!({})).unwrap_err();
    assert!(err.contains("no turn is running"), "{err}");
    assert!(!token.is_detached());

    // Running: THE session's handle is flagged — detached, not cancelled.
    *busy.lock().unwrap() = true;
    let out = tool.execute(json!({})).unwrap();
    assert_eq!(out["detached"], json!(true));
    assert!(token.is_detached() && !token.is_cancelled());
    *busy.lock().unwrap() = false;

    // A job started by the session nudges the session's soft-interrupt queue.
    // `job_start` is only registered under shell-tools, so the bare
    // no-mcp profile has no job tools to observe a nudge from.
    #[cfg(feature = "shell-tools")]
    {
        let job = registry
            .get("job_start")
            .expect("job_start registered")
            .execute(json!({"command": "sh -c 'sleep 0.2'"}))
            .unwrap();
        let id = job["job"].as_str().unwrap().to_string();
        common::wait_until(common::WAIT, "the finished job's interrupt notice", || {
            !token.interrupts().is_empty()
        });
        let q = token.interrupts().drain();
        assert_eq!(q.len(), 1, "{q:?}");
        assert!(q[0].text.contains(&id), "{}", q[0].text);
    }
    #[cfg(not(feature = "shell-tools"))]
    let _ = registry;
    let _ = std::fs::remove_dir_all(&dir);
}
