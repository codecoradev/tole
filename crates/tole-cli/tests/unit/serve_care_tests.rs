//! The care route inside the process (#1378): the pieces an HTTP test cannot
//! reach, a handle and a log from one incarnation, a helper that is still
//! running, a session without a care control.

use super::super::support::*;
use crate::serve::*;
use tole_cli::approvals::care::{self, Care, CareHandle, ChildProbe};

fn setup(tag: &str) -> (crate::test_dir::TestDir, State, std::path::PathBuf) {
    let base = crate::test_dir::TestDir::new(tag);
    let (root, sessions) = (base.join("ws"), base.join("sessions"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&sessions).unwrap();
    let state = test_state(root.clone(), sessions);
    (base, state, root)
}

fn post(state: &State, id: &str, word: &str) -> (u16, serde_json::Value) {
    let body = json!({"care": word}).to_string();
    route(state, "POST", &format!("/sessions/{id}/care"), &body)
}

fn lines(st: &tole_cli::session_host::SessionState) -> usize {
    std::fs::read_to_string(&st.path).unwrap().lines().count()
}

/// The handle the route narrows and the log it writes belong to the SAME
/// incarnation of the session, even when the live map gives the id to another
/// one between two lookups (eviction, then a resume). The hook fires right
/// before the route's one lookup and swaps the entry for a second session.
#[test]
fn the_handle_and_the_log_are_of_one_incarnation() {
    let (_base, state, root) = setup("tole-care-stale");
    let id = open_session(&state, &root);
    let first = lock_sessions(&state.sessions).get(&id).cloned().unwrap();
    // A second session stands for the id's next incarnation.
    let other_id = open_session(&state, &root);
    let second = lock_sessions(&state.sessions)
        .get(&other_id)
        .cloned()
        .unwrap();
    let (first_lines, second_lines) = (lines(&first), lines(&second));
    let swap = {
        let (map, id, second) = (state.sessions.clone(), id.clone(), second.clone());
        move || {
            let _ = lock_sessions(&map).admit(id.clone(), second.clone());
        }
    };
    session_routes::BEFORE_LOOKUP.with(|h| *h.borrow_mut() = Some(Box::new(swap)));
    let (status, v) = post(&state, &id, "ask_first");
    session_routes::BEFORE_LOOKUP.with(|h| *h.borrow_mut() = None);
    assert_eq!(status, 200, "{v}");
    // Exactly one of the two got the record, and it is the one whose handle moved.
    let (a, b) = (first.care.clone().unwrap(), second.care.clone().unwrap());
    let moved = [a.get() == Care::AskFirst, b.get() == Care::AskFirst];
    let wrote = [lines(&first) > first_lines, lines(&second) > second_lines];
    assert_eq!(
        moved, wrote,
        "a handle moved without its log, or the reverse"
    );
    assert_eq!(moved.iter().filter(|m| **m).count(), 1);
}

struct Running;
impl ChildProbe for Running {
    fn unsettled(&self) -> bool {
        true
    }
}

/// A helper that is running keeps what it was given at its start, and nothing
/// can tighten it: the route says so (409) and writes nothing, then works.
#[test]
fn the_route_waits_for_a_running_helper_and_writes_nothing_meanwhile() {
    let (_base, state, root) = setup("tole-care-helper");
    let id = open_session(&state, &root);
    let st = lock_sessions(&state.sessions).get(&id).cloned().unwrap();
    let handle = st.care.clone().unwrap();
    let probe = std::sync::Arc::new(Running);
    let weak: std::sync::Weak<dyn ChildProbe> = std::sync::Arc::downgrade(&probe) as _;
    handle.set_probe(weak);
    let before = lines(&st);
    let (status, v) = post(&state, &id, "ask_first");
    assert_eq!(status, 409, "{v}");
    assert!(v["error"].as_str().unwrap().contains("helper"), "{v}");
    assert_eq!(
        (v["care"].as_str(), handle.get()),
        (Some("configured"), Care::Configured)
    );
    assert_eq!(lines(&st), before, "a refused request writes nothing");
    drop(probe); // the helper is gone
    let (status, v) = post(&state, &id, "ask_first");
    assert_eq!((status, handle.get()), (200, Care::AskFirst), "{v}");
}

/// A host that opened a session without a care handle has no care control:
/// the route refuses instead of moving a handle nothing reads.
#[test]
fn a_session_without_a_care_handle_answers_409() {
    let (_base, state, root) = setup("tole-care-none");
    let id = open_session(&state, &root);
    let st = lock_sessions(&state.sessions).get(&id).cloned().unwrap();
    let mut bare = st.clone();
    bare.care = None;
    let _ = lock_sessions(&state.sessions).admit(id.clone(), bare);
    let (status, v) = post(&state, &id, "ask_first");
    assert_eq!(status, 409, "{v}");
    assert!(v.get("care").is_none(), "{v}");
}

/// A fork of a tightened task starts at the floor of its source, and a fork of
/// an untouched one records nothing.
#[test]
fn a_fork_keeps_the_care_of_its_source() {
    let (_base, state, root) = setup("tole-care-fork");
    let (id, _) = session_with_a_turn(&state, &root);
    let fork = |id: &str| {
        let (s, v) = route(&state, "POST", &format!("/sessions/{id}/fork"), "{}");
        assert_eq!(s, 200, "{v}");
        let dir = lock_sessions(&state.sessions).get(id).cloned().unwrap();
        let path = dir
            .path
            .parent()
            .unwrap()
            .join(format!("{}.jsonl", v["id"].as_str().unwrap()));
        tole_core::storage::JsonlStorage::open_read_only(path).unwrap()
    };
    assert_eq!(care::recorded_floor(&fork(&id)), Care::Configured);
    assert_eq!(post(&state, &id, "ask_first").0, 200);
    assert_eq!(care::recorded_floor(&fork(&id)), Care::AskFirst);
    let _ = CareHandle::default();
}

/// A fork whose care entry cannot be written is not left behind: the route says
/// 500 and the only file it made is gone, so no later resume of it can start at
/// `configured`. The source is untouched and a fork that works still works.
#[test]
fn a_fork_whose_care_cannot_be_written_leaves_no_file_behind() {
    let (_base, state, root) = setup("tole-care-fork-fail");
    let (id, _) = session_with_a_turn(&state, &root);
    assert_eq!(post(&state, &id, "ask_first").0, 200);
    let st = lock_sessions(&state.sessions).get(&id).cloned().unwrap();
    let dir = st.path.parent().unwrap().to_path_buf();
    let files = || {
        let mut v: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
            .map(|e| e.path())
            .collect();
        v.sort();
        v
    };
    let (before, source) = (files(), std::fs::read(&st.path).unwrap());
    session_routes::FAIL_FLOOR_WRITE.with(|f| f.set(true));
    let (s, v) = route(&state, "POST", &format!("/sessions/{id}/fork"), "{}");
    session_routes::FAIL_FLOOR_WRITE.with(|f| f.set(false));
    assert_eq!(s, 500, "{v}");
    assert!(v["error"].as_str().unwrap().contains("care"), "{v}");
    assert_eq!(files(), before, "a failed fork leaves no session file");
    assert_eq!(
        std::fs::read(&st.path).unwrap(),
        source,
        "the source is untouched"
    );
    let (s, v) = route(&state, "POST", &format!("/sessions/{id}/fork"), "{}");
    assert_eq!(s, 200, "{v}");
    assert_eq!(files().len(), before.len() + 1);
}

/// A plan-mode session records its level when it opens, so the file resumed
/// later starts at `ask_first` at the least, not at `configured`.
#[test]
fn a_plan_mode_session_records_its_level_and_resumes_no_looser_than_ask_first() {
    let (_base, state, root) = setup("tole-care-plan");
    let body = json!({"cwd": root.to_str().unwrap(), "plan_mode": true}).to_string();
    let (s, v) = route(&state, "POST", "/sessions", &body);
    assert_eq!(s, 200, "{v}");
    let id = v["sessionId"].as_str().unwrap().to_string();
    let st = lock_sessions(&state.sessions).get(&id).cloned().unwrap();
    assert_eq!(st.care.as_ref().unwrap().get(), Care::LookOnly);
    let log = tole_core::storage::JsonlStorage::open_read_only(&st.path).unwrap();
    assert_eq!(care::recorded_floor(&log), Care::AskFirst);
    // An ordinary session writes no entry at open.
    let other = open_session(&state, &root);
    let ost = lock_sessions(&state.sessions).get(&other).cloned().unwrap();
    let olog = tole_core::storage::JsonlStorage::open_read_only(&ost.path).unwrap();
    assert_eq!(care::recorded_floor(&olog), Care::Configured);
    drop((log, olog, st, ost));
    // Evicted, then resumed (a resume cannot ask for plan mode).
    *lock_sessions(&state.sessions) = tole_cli::session_host::Sessions::default();
    let (s, v) = route(
        &state,
        "POST",
        "/sessions",
        &json!({"resume": id}).to_string(),
    );
    assert_eq!(s, 200, "{v}");
    let st = lock_sessions(&state.sessions).get(&id).cloned().unwrap();
    assert_eq!(st.care.as_ref().unwrap().get(), Care::AskFirst);
}
