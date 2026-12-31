//! #995: a session that is opened again: a refusal holds, and only a log that the process
//! before sealed at its clean end brings auto mode back.

use super::*;
use tole_cli::approvals::auto::{AutoReason, Finished};

/// A clean restart: the same files, a new process's memory.
fn restarted(old: State, base: &TestDir) -> State {
    seal_all(&old);
    crashed(old, base)
}

/// The same after an end that nothing prepared.
fn crashed(old: State, base: &TestDir) -> State {
    drop(old);
    let s = state(base);
    install(&s, Duration::from_secs(600));
    s
}

/// What a person refused is in the session's log with the decision itself, so no
/// judge is asked about it after a restart either.
#[test]
fn a_persons_deny_outlives_a_restart() {
    let base = TestDir::new("tole-serve-auto-denied");
    let s = state(&base);
    std::fs::write(base.join("ws/docs/b.md"), "teh\n").unwrap();
    install(&s, Duration::from_secs(600));
    let (_, v) = post(&s, "/sessions", json!({"profile": "on"}));
    let id = v["sessionId"].as_str().unwrap().to_string();
    assert!(auto_on(&s, &id));
    let asked = s.approvals.list(None).remove(0).id;
    let path = format!("/approvals/{asked}/decision");
    assert_eq!(post(&s, &path, json!({"decision": "deny"})).0, 200);
    let log = log_of(&base, &id);
    assert_eq!(post(&s, &path, json!({"decision": "deny"})).0, 200);
    assert_eq!(log_of(&base, &id), log, "a repeat records nothing");
    assert!(!auto_on(&s, &id));
    let s = restarted(s, &base);
    let (status, v) = post(&s, "/sessions", json!({"resume": id}));
    assert_eq!(status, 200, "{v}");
    assert!(!auto_on(&s, &id), "the log says a person refused it");
    assert!(auto_on_for(&s, &id, "docs/b.md"), "and nothing else");
}

/// An opted-in session with one approval that waits: its id and the approval's.
fn asked(s: &State) -> (String, String) {
    let (_, v) = post(s, "/sessions", json!({"profile": "on"}));
    let id = v["sessionId"].as_str().unwrap().to_string();
    assert!(auto_on(s, &id));
    (id, s.approvals.list(None).remove(0).id)
}

/// Is auto mode on for session `id` when it is opened again?
fn on_when_reopened(s: &State, id: &str) -> bool {
    let (status, v) = post(s, "/sessions", json!({"resume": id, "profile": "on"}));
    assert_eq!(status, 200, "{v}");
    auto_on_for(s, id, "docs/n.md")
}

/// Adds what a turn writes: its entries, and the machine at rest again.
fn turn(s: &State, id: &str) {
    use tole_core::entry::{EntryType, NewEntry};
    use tole_core::state::{Pc, StateTransition};
    let live = lock_sessions(&s.sessions).get(id).cloned().unwrap();
    let mut log = live.storage.lock().unwrap();
    for (role, pc) in [("user", Pc::Planning), ("assistant", Pc::Final)] {
        let said = json!({"role": role, "text": "hi"});
        let e = NewEntry::root(EntryType::new(EntryType::MESSAGE), said);
        let to = StateTransition::from(log.state().seq, pc);
        log.commit(Commit::new().entry(e).transition(to)).unwrap();
    }
}

/// A clean end brings auto mode back, each time; after any other end it stays off, also
/// when the next ends are clean.
#[test]
fn only_a_clean_end_brings_auto_mode_back() {
    let base = TestDir::new("tole-serve-auto-clean-end");
    let mut s = state(&base);
    install(&s, Duration::from_secs(600));
    let (id, _) = asked(&s);
    for _ in 0..2 {
        turn(&s, &id);
        s = restarted(s, &base);
        assert!(on_when_reopened(&s, &id));
    }
    turn(&s, &id);
    s = crashed(s, &base);
    assert!(!on_when_reopened(&s, &id));
    turn(&s, &id);
    s = restarted(s, &base);
    assert!(!on_when_reopened(&s, &id), "off is for good");
}

/// The opt-out of a request holds for a session that could have had it, and later too.
#[test]
fn an_opt_out_of_a_sealed_session_is_for_good() {
    let base = TestDir::new("tole-serve-auto-sealed-off");
    let s = state(&base);
    install(&s, Duration::from_secs(600));
    let (id, _) = asked(&s);
    let s = restarted(s, &base);
    let off = json!({"resume": id, "approval_auto": false});
    assert_eq!(post(&s, "/sessions", off).0, 200);
    assert!(!auto_on(&s, &id));
    let s = restarted(s, &base);
    assert!(!on_when_reopened(&s, &id));
}

/// Another program, or a serve without auto mode, continued the session: what a person
/// answered there is not known here.
#[test]
fn a_session_that_ran_without_auto_mode_stays_off() {
    let base = TestDir::new("tole-serve-auto-elsewhere");
    let s = state(&base);
    install(&s, Duration::from_secs(600));
    let (id, _) = asked(&s);
    seal_all(&s);
    drop(s);
    let plain = state(&base);
    assert_eq!(post(&plain, "/sessions", json!({"resume": id})).0, 200);
    turn(&plain, &id);
    let s = restarted(plain, &base);
    assert!(!on_when_reopened(&s, &id));
}

/// Eviction ends a session without a seal: its entries can still be denied.
#[test]
fn an_evicted_session_stays_off() {
    let base = TestDir::new("tole-serve-auto-evicted");
    let s = state(&base);
    install(&s, Duration::from_secs(600));
    let (id, _) = asked(&s);
    *lock_sessions(&s.sessions) = Default::default();
    assert!(!on_when_reopened(&s, &id));
    let s = restarted(s, &base);
    assert!(!on_when_reopened(&s, &id));
}

/// The deny that the log could not take: the answer is an error, and no later open, after
/// clean ends and further turns, takes the log for complete.
#[test]
fn a_deny_that_was_never_written_keeps_it_off() {
    let base = TestDir::new("tole-serve-auto-lost");
    let mut s = state(&base);
    install(&s, Duration::from_secs(600));
    let (id, first) = asked(&s);
    let file = base.join(format!("sessions/{id}.jsonl"));
    // An earlier request was allowed: the log holds an answer for each request it shows.
    s.approvals.decide(&first, true);
    crate::serve::approval_audit::write_approval_audit(&s, &id, &first, true, "edit_file", &[])
        .unwrap();
    assert!(auto_on_for(&s, &id, "docs/n.md"));
    let second = s.approvals.list(None).pop().unwrap().id;
    // The log refuses every write of a handle whose file somebody else changed.
    let good = std::fs::read(&file).unwrap();
    std::fs::write(&file, [good.as_slice(), b"x"].concat()).unwrap();
    let path = format!("/approvals/{second}/decision");
    let deny = json!({"decision": "deny"});
    assert_eq!(post(&s, &path, deny.clone()).0, 500);
    std::fs::write(&file, &good).unwrap();
    for _ in 0..2 {
        s = restarted(s, &base);
        assert!(!on_when_reopened(&s, &id));
        turn(&s, &id);
    }
}

/// A log that was renamed or copied: the queue knows the session by the new name, its
/// header says the old one.
#[test]
fn a_renamed_log_stays_off_and_its_refusals_hold() {
    let base = TestDir::new("tole-serve-auto-renamed");
    let s = state(&base);
    install(&s, Duration::from_secs(600));
    let (id, first) = asked(&s);
    let path = format!("/approvals/{first}/decision");
    assert_eq!(post(&s, &path, json!({"decision": "deny"})).0, 200);
    let s = restarted(s, &base);
    let copy = format!("{id}-copy");
    let at = |id: &str| base.join(format!("sessions/{id}.jsonl"));
    std::fs::copy(at(&id), at(&copy)).unwrap();
    assert!(!on_when_reopened(&s, &copy));
    // Under the name that is asked for, not the one in the header.
    let keys: Vec<String> = log_of(&base, &id)
        .split("approval_denied_")
        .skip(1)
        .map(|k| k.split('"').next().unwrap().to_string())
        .collect();
    assert_eq!(keys.len(), 2);
    let mode = s.approvals.auto_mode().unwrap();
    assert!(mode.is_refused(&copy, &keys) && !mode.is_refused(&id, &keys));
    assert!(on_when_reopened(&s, &id), "the original is what it was");
}

/// A turn holds the log for minutes: a late deny is answered at once, one thread per
/// session waits to record what came in, and the clean end of serve waits for it.
#[test]
fn a_late_deny_does_not_wait_for_a_running_turn() {
    let base = TestDir::new("tole-serve-auto-late-busy");
    let s = state(&base);
    std::fs::write(base.join("ws/docs/b.md"), "teh\n").unwrap();
    install(&s, Duration::from_secs(600));
    let (id, first) = asked(&s);
    assert!(auto_on_for(&s, &id, "docs/b.md"));
    let second = s.approvals.list(None).pop().unwrap().id;
    for id in [&first, &second] {
        // Not through the route, which would start a turn at a provider.
        s.approvals.decide(id, true);
    }
    let live = lock_sessions(&s.sessions).get(&id).cloned().unwrap();
    let running = live.storage.lock().unwrap();
    let start = std::time::Instant::now();
    for id in [&first, &second, &first] {
        let path = format!("/approvals/{id}/decision");
        let (status, v) = post(&s, &path, json!({"decision": "deny"}));
        assert_eq!((status, &v["refusalRecorded"]), (409, &json!(false)), "{v}");
        assert!(v["error"].as_str().unwrap().contains("from now on"), "{v}");
    }
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(
        s.ready.helpers.running(),
        1,
        "one writer, and serve waits for it"
    );
    assert!(!log_of(&base, &id).contains("approval_denied_"));
    seal_all(&s);
    assert!(!log_of(&base, &id).contains("sealed"));
    drop(running);
    wait_until(Duration::from_secs(20), "the writer", || {
        s.ready.helpers.running() == 0
    });
    let log = log_of(&base, &id);
    assert!(log.contains(&first) && log.contains(&second), "{log}");
    // The next one finds the log free.
    let path = format!("/approvals/{first}/decision");
    let (status, v) = post(&s, &path, json!({"decision": "deny"}));
    assert_eq!((status, &v["refusalRecorded"]), (409, &Value::Null), "{v}");
    drop(live);
    let s = restarted(s, &base);
    assert!(on_when_reopened(&s, &id));
    assert!(!auto_on(&s, &id) && !auto_on_for(&s, &id, "docs/b.md"));
}

/// A fork copies no record of what a person refused in its source.
#[test]
fn a_fork_of_a_sealed_session_stays_off() {
    let base = TestDir::new("tole-serve-auto-fork");
    let s = state(&base);
    install(&s, Duration::from_secs(600));
    let (id, _) = asked(&s);
    turn(&s, &id);
    let s = restarted(s, &base);
    assert!(on_when_reopened(&s, &id));
    let (_, v) = post(&s, &format!("/sessions/{id}/fork"), json!({}));
    let fork = v["id"].as_str().unwrap_or_else(|| panic!("{v}"));
    assert!(!on_when_reopened(&s, fork));
}

/// A person's deny that comes after the automatic decision is still a 409, but the
/// refusal is recorded: neither the same call nor a reworded one on that file is
/// judged later, nor after a restart. The decision's own record is not touched.
#[test]
fn a_late_deny_is_recorded_and_outlives_a_restart() {
    for allow in [true, false] {
        let base = TestDir::new("tole-serve-auto-late");
        let s = state(&base);
        std::fs::write(base.join("ws/docs/b.md"), "teh\n").unwrap();
        install(&s, Duration::ZERO);
        let (_, v) = post(&s, "/sessions", json!({"profile": "on"}));
        let id = v["sessionId"].as_str().unwrap().to_string();
        assert!(auto_on(&s, &id));
        let job = s.approvals.claim_due().remove(0);
        assert!(s.approvals.claim_commit(&job.id));
        let verdict = allow.then_some(()).ok_or(AutoReason::Refused);
        let end = s.approvals.finish_auto(&job.id, verdict);
        assert_eq!(end, Finished::Applied);
        let path = format!("/approvals/{}/decision", job.id);
        let (status, v) = post(&s, &path, json!({"decision": "allow"}));
        assert_eq!((status, &v["decidedBy"]), (409, &json!("auto")));
        assert!(!log_of(&base, &id).contains("approval_denied_"));
        let (status, v) = post(&s, &path, json!({"decision": "deny"}));
        assert_eq!((status, &v["decidedBy"]), (409, &json!("auto")));
        let log = log_of(&base, &id);
        assert!(log.contains("approval_denied_"), "{log}");
        assert!(!log.contains(&format!("\"approval_{}\"", job.id)), "{log}");
        assert!(!s.approvals.has_pending(&id), "the unspent grant is gone");
        assert!(!auto_on(&s, &id), "refused in this process");
        let s = restarted(s, &base);
        assert_eq!(post(&s, "/sessions", json!({"resume": id})).0, 200);
        assert!(!auto_on(&s, &id), "allow: {allow}");
        let reworded = json!({"path": "docs/a.md", "old_hash": "0", "old_text": "teh t",
                              "new_text": "the t"});
        let st = lock_sessions(&s.sessions).get(&id).cloned().unwrap();
        st.registry.decide("edit_file", &reworded).unwrap();
        let row = s.approvals.list(Some(&id)).pop().unwrap();
        assert!(row.auto.unwrap().due_at_ms().is_none(), "allow: {allow}");
        assert!(auto_on_for(&s, &id, "docs/b.md"), "nothing else is refused");
    }
}

/// The same for a deny that takes back the person's own allow.
#[test]
fn a_deny_after_an_allow_is_recorded() {
    let base = TestDir::new("tole-serve-auto-late-human");
    let s = state(&base);
    install(&s, Duration::from_secs(600));
    let (_, v) = post(&s, "/sessions", json!({"profile": "on"}));
    let id = v["sessionId"].as_str().unwrap().to_string();
    assert!(auto_on(&s, &id));
    let asked = s.approvals.list(None).remove(0).id;
    // Not through the route, which would start a turn at a provider.
    s.approvals.decide(&asked, true);
    let path = format!("/approvals/{asked}/decision");
    let (status, v) = post(&s, &path, json!({"decision": "deny"}));
    assert_eq!((status, &v["decidedBy"]), (409, &json!("human")), "{v}");
    assert!(log_of(&base, &id).contains("approval_denied_"));
    let s = restarted(s, &base);
    assert_eq!(post(&s, "/sessions", json!({"resume": id})).0, 200);
    assert!(!auto_on(&s, &id));
}

/// The server stopped between a request and its record in the log, so that a deny in
/// between left no trace: the open that settles the turn has auto mode off, and so has
/// every later one.
#[test]
fn a_turn_cut_off_before_its_request_was_recorded_is_never_judged() {
    use tole_core::state::{Pc, StateTransition};
    let base = TestDir::new("tole-serve-auto-cut");
    let s = state(&base);
    install(&s, Duration::from_secs(600));
    let (_, v) = post(&s, "/sessions", json!({"profile": "on"}));
    let id = v["sessionId"].as_str().unwrap().to_string();
    let live = lock_sessions(&s.sessions).get(&id).cloned().unwrap();
    {
        let mut log = live.storage.lock().unwrap();
        let planning = StateTransition::from(log.state().seq, Pc::Planning);
        log.commit(Commit::new().transition(planning)).unwrap();
    }
    drop(live);
    let mut s = restarted(s, &base);
    for cut_off in [json!(true), Value::Null] {
        let (status, v) = post(&s, "/sessions", json!({"resume": id}));
        assert_eq!((status, &v["interrupted"]), (200, &cut_off), "{v}");
        assert!(!auto_on(&s, &id), "{cut_off}");
        s = restarted(s, &base);
    }
}

/// When the refusal cannot be written the answer is an error, it holds in this
/// process, and the same deny sent again writes it.
#[test]
fn a_late_deny_that_cannot_be_written_is_refused_loudly() {
    let base = TestDir::new("tole-serve-auto-late-fail");
    let s = state(&base);
    install(&s, Duration::ZERO);
    let (_, v) = post(&s, "/sessions", json!({"profile": "on"}));
    let id = v["sessionId"].as_str().unwrap().to_string();
    assert!(auto_on(&s, &id));
    let job = s.approvals.claim_due().remove(0);
    assert!(s.approvals.claim_commit(&job.id));
    let no = Err(AutoReason::Refused);
    assert_eq!(s.approvals.finish_auto(&job.id, no), Finished::Applied);
    // The session is evicted and its file is away.
    *lock_sessions(&s.sessions) = Default::default();
    let (file, away) = (base.join(format!("sessions/{id}.jsonl")), base.join("away"));
    std::fs::rename(&file, &away).unwrap();
    let path = format!("/approvals/{}/decision", job.id);
    let (status, v) = post(&s, &path, json!({"decision": "deny"}));
    assert_eq!((status, &v["status"]), (500, &json!("denied")), "{v}");
    std::fs::rename(&away, &file).unwrap();
    // A child that a parallel test forks can hold the log's lock for a moment.
    wait_until(Duration::from_secs(20), "the record", || {
        post(&s, &path, json!({"decision": "deny"})).0 == 409
    });
    assert!(log_of(&base, &id).contains("approval_denied_"));
}

/// Without `--sessions-dir` a copied workspace holds the same id. Two resumes at once: the
/// copy, which lost a deny, is opened first and goes live last, after the sealed one.
#[test]
fn a_second_log_of_the_same_id_is_not_sealed() {
    let base = TestDir::new("tole-serve-auto-two-logs");
    let two = |s: State| State {
        sessions_dir: None,
        ..s
    };
    let s = two(state(&base));
    install(&s, Duration::from_secs(600));
    let cwd = |d: &str| base.join("ws").join(d);
    let at = |d: &str, id: &str| cwd(d).join(format!(".tole/sessions/{id}.jsonl"));
    std::fs::create_dir_all(cwd("a")).unwrap();
    std::fs::create_dir_all(cwd("b/.tole/sessions")).unwrap();
    let (code, v) = post(&s, "/sessions", json!({"profile": "on", "cwd": cwd("a")}));
    assert_eq!(code, 200, "{v}");
    let id = v["sessionId"].as_str().unwrap().to_string();
    std::fs::copy(at("a", &id), at("b", &id)).unwrap();
    seal_all(&s);
    drop(s);
    let s = two(state(&base));
    install(&s, Duration::from_secs(600));
    let open = |d: &str| {
        let body = json!({"resume": id, "profile": "on", "cwd": cwd(d)});
        assert_eq!(post(&s, "/sessions", body).0, 200);
        let mut live = lock_sessions(&s.sessions);
        let opened = live.get(&id).cloned().unwrap();
        *live = Default::default();
        opened
    };
    let (b, _a) = (open("b"), open("a"));
    assert!(lock_sessions(&s.sessions).admit(id.clone(), b).is_ok());
    seal_all(&s);
    let read = |d| std::fs::read_to_string(at(d, &id)).unwrap();
    assert!(read("a").contains("approval_auto_sealed"));
    assert!(!read("b").contains("approval_auto_sealed"));
}

/// A cron run or a mission holds its own log until it ends, and is never reviewed: a late
/// deny of its approval is the ordinary conflict, and leaves that log alone.
#[test]
fn a_late_deny_in_an_unattended_run_is_an_ordinary_conflict() {
    let base = TestDir::new("tole-serve-auto-late-cron");
    let s = state(&base);
    install(&s, Duration::from_secs(600));
    let dir = base.join("sessions");
    let _run = tole_core::storage::JsonlStorage::create(&dir, "cron-1", None).unwrap();
    let input = json!({"path": "docs/a.md"});
    let req = tole_core::approval::ToolRequest {
        tool: "edit_file",
        risk: tole_core::tool::Risk::Write,
        input: &input,
        description: String::new(),
        summary: None,
        target: None,
    };
    let (call, file) = ((1, "digest".to_string()), dir.join("cron-1.jsonl"));
    let id = s.approvals.queue_call("cron-1", &req, call, file);
    s.approvals.decide(&id, true);
    let before = log_of(&base, "cron-1");
    let path = format!("/approvals/{id}/decision");
    let (status, v) = post(&s, &path, json!({"decision": "deny"}));
    assert_eq!((status, &v["status"]), (409, &json!("approved")), "{v}");
    assert_eq!(v["error"], "approval already approved");
    assert!(v.get("refusalRecorded").is_none(), "{v}");
    assert_eq!(log_of(&base, "cron-1"), before);
}
