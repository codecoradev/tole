use super::*;

struct TmpDir(crate::test_dir::TestDir);
impl TmpDir {
    fn new(tag: &str) -> Self {
        Self(crate::test_dir::TestDir::new(&format!("tole-evict-{tag}")))
    }
    fn path(&self) -> &std::path::Path {
        self.0.path()
    }
}

fn state(dir: &std::path::Path, name: &str, busy: bool) -> SessionState {
    let storage = tole_core::storage::JsonlStorage::create(dir, name, None).unwrap();
    SessionState {
        storage: StdArc::new(Mutex::new(storage)),
        path: dir.join(format!("{name}.jsonl")),
        registry: StdArc::new(tole_core::tool::ToolRegistry::new()),
        system_prompt: None,
        memory: None,
        first_prompt_done: StdArc::new(Mutex::new(false)),
        busy: StdArc::new(Mutex::new(busy)),
        cancel: tole_core::cancel::CancelToken::default(),
        tool_ids: StdArc::new(Mutex::new(0)),
        settles: StdArc::default(),
        model: None,
        profile: None,
        status: StdArc::default(),
        care: None,
    }
}

#[test]
fn admit_replaces_an_idle_id_refuses_a_busy_one_and_evicts_for_a_new_one() {
    let dir = TmpDir::new("admit");
    let mut s = Sessions::default();
    assert_eq!(
        s.admit_capped("a".into(), state(dir.path(), "a", false), 2),
        Ok(vec![])
    );
    // Re-open of an idle id: replaced in place, nothing evicted.
    assert_eq!(
        s.admit_capped("a".into(), state(dir.path(), "a2", false), 2),
        Ok(vec![])
    );
    assert_eq!(s.len(), 1);
    assert_eq!(
        s.admit_capped("b".into(), state(dir.path(), "b", true), 2),
        Ok(vec![])
    );
    // A busy live id is never swapped out from under its turn.
    assert_eq!(
        s.admit_capped("b".into(), state(dir.path(), "b2", false), 2),
        Err(AdmitError::Busy)
    );
    // A new id at capacity evicts the idle one, never the busy one.
    assert_eq!(
        s.admit_capped("c".into(), state(dir.path(), "c", true), 2),
        Ok(vec!["a".to_string()])
    );
    assert!(s.get("b").is_some() && s.get("c").is_some());
    assert_eq!(
        s.admit_capped("d".into(), state(dir.path(), "d", false), 2),
        Err(AdmitError::AtCapacity)
    );
}

#[test]
fn claim_turn_marks_busy_resets_a_stale_cancel_and_releases_on_drop() {
    let dir = TmpDir::new("claim");
    let mut s = Sessions::default();
    s.admit("a".into(), state(dir.path(), "a", false)).unwrap();
    assert!(s.claim_turn("nope").is_err());
    assert!(s.cancel("a"), "a stale cancel before the turn");
    let (st, guard) = s.claim_turn("a").unwrap();
    assert!(!st.cancel.is_cancelled(), "the claim clears it");
    assert!(s.is_busy("a"));
    assert_eq!(
        s.claim_turn("a").err().as_deref(),
        Some("session is busy running a turn")
    );
    drop(guard);
    assert!(!s.is_busy("a"));
    assert!(!s.cancel("nope"));
}

#[test]
fn resolve_id_uses_the_explicit_id_or_the_only_session() {
    let dir = TmpDir::new("resolve");
    let mut s = Sessions::default();
    assert_eq!(s.resolve_id(None), Err(AMBIGUOUS_SESSION.to_string()));
    s.admit("a".into(), state(dir.path(), "a", false)).unwrap();
    assert_eq!(s.resolve_id(None), Ok("a".to_string()));
    assert_eq!(s.resolve_id(Some("x")), Ok("x".to_string()));
    s.admit("b".into(), state(dir.path(), "b", false)).unwrap();
    assert_eq!(s.resolve_id(None), Err(AMBIGUOUS_SESSION.to_string()));
}

#[test]
fn shutdown_detaches_every_running_turn_and_only_those() {
    let dir = TmpDir::new("shutdown");
    let shared: SharedSessions = StdArc::default();
    assert_eq!(detach_running_turns(&shared), 0, "no sessions");
    {
        let mut s = lock_sessions(&shared);
        s.admit("idle".into(), state(dir.path(), "idle", false))
            .unwrap();
        s.admit("one".into(), state(dir.path(), "one", true))
            .unwrap();
        s.admit("two".into(), state(dir.path(), "two", true))
            .unwrap();
    }
    // Each pass counts the turns still running and asks them to detach.
    assert_eq!(detach_running_turns(&shared), 2);
    assert_eq!(detach_running_turns(&shared), 2, "repeatable");
    let s = lock_sessions(&shared);
    assert!(s.get("one").unwrap().cancel.is_detached());
    assert!(s.get("two").unwrap().cancel.is_detached());
    assert!(
        !s.get("idle").unwrap().cancel.is_detached(),
        "a settled session is not flagged: the flag would detach its next turn"
    );
    // A turn that settled stops being counted.
    *s.get("one").unwrap().busy.lock().unwrap() = false;
    drop(s);
    assert_eq!(detach_running_turns(&shared), 1);
}

#[test]
fn below_cap_evicts_nothing() {
    let dir = TmpDir::new("below");
    let mut s = Sessions::default();
    s.map.insert("a".into(), state(dir.path(), "a", false));
    assert_eq!(s.evict_for_insert(2), Ok(vec![]));
    assert_eq!(s.map.len(), 1);
}

#[test]
fn at_cap_evicts_an_idle_session_and_reports_its_id() {
    let dir = TmpDir::new("atcap");
    let mut s = Sessions::default();
    s.map.insert("busy".into(), state(dir.path(), "busy", true));
    s.map
        .insert("idle".into(), state(dir.path(), "idle", false));
    let evicted = s.evict_for_insert(2).unwrap();
    assert_eq!(evicted, vec!["idle".to_string()]);
    assert!(s.map.contains_key("busy"), "busy session must survive");
    assert_eq!(s.map.len(), 1);
}

#[test]
fn all_busy_at_cap_errors_and_evicts_nothing() {
    let dir = TmpDir::new("allbusy");
    let mut s = Sessions::default();
    s.map.insert("a".into(), state(dir.path(), "a", true));
    s.map.insert("b".into(), state(dir.path(), "b", true));
    assert_eq!(s.evict_for_insert(2), Err(AllSessionsBusy));
    assert_eq!(s.map.len(), 2);
}

#[test]
fn eviction_takes_the_least_recently_used_idle_session() {
    let dir = TmpDir::new("lru");
    let mut s = Sessions::default();
    for n in ["a", "b", "c"] {
        s.admit(n.into(), state(dir.path(), n, false)).unwrap();
    }
    // `a` is the oldest admitted, but a turn claims it: `b` is now LRU.
    drop(s.claim_turn("a").unwrap());
    let evicted = s.admit_capped("d".into(), state(dir.path(), "d", false), 3);
    assert_eq!(evicted, Ok(vec!["b".to_string()]));
    let evicted = s.admit_capped("e".into(), state(dir.path(), "e", false), 3);
    assert_eq!(evicted, Ok(vec!["c".to_string()]));
}

#[test]
fn a_kept_session_is_never_the_victim() {
    let dir = TmpDir::new("keep");
    let mut s = Sessions::default();
    s.set_keep(Box::new(|id| id == "a"));
    for n in ["a", "b"] {
        s.admit(n.into(), state(dir.path(), n, false)).unwrap();
    }
    // `a` is the least recently used, yet kept: `b` goes.
    assert_eq!(s.evict_for_insert(2), Ok(vec!["b".to_string()]));
    assert!(s.map.contains_key("a"));
    // Nothing left to evict: refused, `a` survives.
    assert_eq!(s.evict_for_insert(1), Err(AllSessionsBusy));
    assert!(s.map.contains_key("a"));
}

/// #979: a full map of idle sessions, an approval queued on the one
/// eviction would pick, a new session admitted: the parked session
/// survives (so its Allow can resume) and the next-oldest goes instead.
#[test]
fn a_session_with_a_pending_approval_survives_admission_at_the_cap() {
    let dir = TmpDir::new("pending");
    let queue = crate::approvals::ApprovalQueue::shared();
    let mut s = Sessions::default();
    let q = StdArc::clone(&queue);
    s.set_keep(Box::new(move |id| q.has_pending(id)));
    let cap = 4;
    for n in ["s0", "s1", "s2", "s3"] {
        s.admit_capped(n.into(), state(dir.path(), n, false), cap)
            .unwrap();
    }
    // `s0` is the least recently used and is parked on an approval.
    let id = queue.queue_entry(
        "s0",
        "write_file",
        "write x",
        1,
        dir.path().join("s0.jsonl"),
    );
    let evicted = s
        .admit_capped("new".into(), state(dir.path(), "new", false), cap)
        .unwrap();
    assert_eq!(evicted, vec!["s1".to_string()]);
    assert!(s.get("s0").is_some(), "the parked session must stay live");
    // Allowed but the resume has not claimed the turn yet: still held, so
    // an admission in that window cannot evict it.
    queue.decide(&id, true);
    let evicted = s
        .admit_capped("mid".into(), state(dir.path(), "mid", false), cap)
        .unwrap();
    assert_eq!(evicted, vec!["s2".to_string()]);
    assert!(
        s.get("s0").is_some(),
        "an approved, not yet resumed session stays"
    );
    // The resume replays the call (consuming the grant): ordinary again.
    assert!(queue.take_one_shot("s0", 1, None));
    let evicted = s
        .admit_capped("newer".into(), state(dir.path(), "newer", false), cap)
        .unwrap();
    assert_eq!(evicted, vec!["s0".to_string()]);
}

#[test]
fn locked_busy_flag_counts_as_busy() {
    let dir = TmpDir::new("locked");
    let mut s = Sessions::default();
    s.map.insert("a".into(), state(dir.path(), "a", false));
    let flag = s.map["a"].busy.clone();
    let _held = flag.lock().unwrap();
    assert_eq!(s.evict_for_insert(1), Err(AllSessionsBusy));
}
