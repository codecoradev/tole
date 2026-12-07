//! The care route inside the process (#1378): the pieces an HTTP test cannot
//! reach, a handle and a log from one incarnation, a helper that is still
//! running, a session without a care control.

use super::support::*;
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
