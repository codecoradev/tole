use super::*;

#[test]
fn a_cancelled_session_stops_waiting_and_records_no_decision() {
    let f = fx("cancel", 3600);
    let p = f.params(&[], false);
    let cancel = p.cancel.clone();
    f.on_nap(move |n, _| {
        if n == 3 {
            cancel.cancel();
        }
    });
    let i = json!({"path": "src/a.rs"});
    assert_eq!(f.with(SECS, p).decide(&write(&i)), Verdict::Deny);
    assert_eq!(f.naps.load(SeqCst), 3);
    let e = f.entries().remove(0);
    assert!(e.decision.is_none() && e.consumed_at.is_none() && e.expired.is_none());
}

#[test]
fn an_allow_after_the_window_or_for_a_settled_node_is_no_allow() {
    // Answered, but the clock is past the window by the time the child looks.
    let f = fx("late", 3600);
    f.on_nap({
        let f2 = f.clone();
        move |_, now| {
            f2.owner(Choice::Allow, now);
            f2.clock.store(T + 5 + 30, SeqCst);
        }
    });
    let i = json!({"path": "src/a.rs"});
    assert_eq!(f.approver(SECS).decide(&write(&i)), Verdict::Deny);
    assert!(f.entries()[0].consumed_at.is_none());
    // The node settles between the allow and the consume.
    let f = fx("settled", 3600);
    let (log, kid) = (f.log.clone(), f.kid.clone());
    f.on_nap({
        let f2 = f.clone();
        move |_, now| {
            f2.owner(Choice::Allow, now);
            let mut d = Delegation::open(FileStore::new(log.clone())).unwrap();
            let out = Outcome::Failed;
            d.settle(&kid, out, Spend::default(), None, None, now)
                .unwrap();
        }
    });
    assert_eq!(f.approver(SECS).decide(&write(&i)), Verdict::Deny);
    assert!(f.entries()[0].consumed_at.is_none());
}

#[test]
fn a_second_open_request_of_the_node_is_denied_without_waiting() {
    let f = fx("pending", 3600);
    let i = json!({"path": "src/a.rs"});
    // The first call parks and is cancelled, leaving its request pending.
    let p = f.params(&[], false);
    let cancel = p.cancel.clone();
    f.on_nap(move |_, _| cancel.cancel());
    assert_eq!(f.with(SECS, p).decide(&write(&i)), Verdict::Deny);
    let before = f.naps.load(SeqCst);
    f.on_nap(|_, _| panic!("a refused request must not wait"));
    assert_eq!(f.approver(SECS).decide(&write(&i)), Verdict::Deny);
    assert_eq!(f.naps.load(SeqCst), before);
    assert_eq!(f.entries().len(), 1);
}

#[test]
fn a_node_without_a_session_cannot_ask() {
    let f = fx("nosession", 3600);
    // A node the log never started has no session to bind a request to.
    let mut d = Delegation::open(FileStore::new(f.log.clone())).unwrap();
    let r = DelegateRequest {
        profile: "p",
        task: "t",
        mode: Mode::Execute,
        budget: BudgetRequest::default(),
        profile_allow: &[],
        workspace: None,
    };
    let node = d.delegate("g", &r, Spend::default(), T).unwrap().node_id;
    let mut env = f.env("1", false);
    env.insert("TOLE_DELEGATION_NODE".into(), node);
    let cfg =
        crate::config::parse("[delegation]\napprovals = \"owner\"\n", Path::new("u.toml")).unwrap();
    let get = move |k: &str| env.get(k).cloned();
    let a = for_child(&get, cfg.delegation.as_ref(), f.params(&[], false)).unwrap();
    let i = json!({"path": "src/a.rs"});
    assert_eq!(a.decide(&write(&i)), Verdict::Deny);
    assert_eq!(f.naps.load(SeqCst), 0);
}

#[test]
fn the_stored_copy_is_redacted_and_a_secret_makes_the_request_owner_only() {
    let f = fx("secret", 3600);
    let p = Params {
        secrets: Arc::new(SecretSet::default().with("DEPLOY_KEY", "s3cr3t-value-123456")),
        ..f.params(&[], false)
    };
    let i = json!({"path": "src/a.rs", "content": "key=s3cr3t-value-123456"});
    let mut r = write(&i);
    r.description = "write src/a.rs with key=s3cr3t-value-123456".into();
    // The owner allows; the consume must carry the fingerprint of the RAW call.
    f.on_nap({
        let f2 = f.clone();
        move |_, now| f2.owner(Choice::Allow, now)
    });
    assert_eq!(f.with(SECS, p).decide(&r), Verdict::Allow);
    let r = f.entries().remove(0).req;
    assert!(!r.input.to_string().contains("s3cr3t") && !r.display.contains("s3cr3t"));
    assert!(r.secrets);
    assert!(r.chain.iter().all(|l| l.skipped == Some(Skip::OwnerOnly)));
    let root = f.log.parent().unwrap().to_str().unwrap();
    let fp = fingerprint(&f.kid, "sess-kid", "write_file", &i, Some("src/a.rs"), root);
    assert_eq!(r.fingerprint, fp);
}

#[test]
fn only_known_builtin_tools_are_readable_by_a_level() {
    let f = fx("origin", 3600);
    let i = json!({"path": "src/a.rs"});
    let a = f.approver(SECS);
    assert_eq!(a.decide(&write(&i)), Verdict::Deny);
    let first = f.entries().remove(0).req;
    assert!(
        first.chain.iter().all(|l| l.skipped.is_none()),
        "{:?}",
        first.chain
    );
    // A different tool of the same node, once the first is over.
    let ext = call("mcp_deploy", Risk::Write, &i);
    assert_eq!(a.decide(&ext), Verdict::Deny);
    let e = f.entries().remove(1).req;
    assert_ne!(e.origin, Origin::Builtin);
    assert!(e.chain.iter().all(|l| l.skipped == Some(Skip::OwnerOnly)));
}

#[test]
fn a_target_in_the_data_dir_or_a_tole_dir_is_protected() {
    let root = tmp("protect");
    let data = tmp("protect-data");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join(".tole")).unwrap();
    let p = |t: Option<&str>, d: Option<&Path>| is_protected(&root, t, d);
    assert!(!p(Some("src/a.rs"), Some(&data)));
    assert!(!p(None, Some(&data)));
    assert!(p(Some(".tole/config.toml"), None));
    // A root inside the data dir: everything under it is protected.
    assert!(is_protected(
        &data,
        Some("delegation/x/approvals.jsonl"),
        Some(&data)
    ));
    // A not-yet-existing file resolves through its existing parent.
    assert!(p(Some(".tole/new/dir/file"), None));
    let bare = tmp("protect-bare");
    assert!(is_protected(&bare, Some(".tole/config.toml"), None));
    assert!(!is_protected(&bare, Some("src/new/dir/file"), None));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&data, root.join("src/link")).unwrap();
        assert!(p(Some("src/link/approvals.jsonl"), Some(&data)));
    }
}

#[cfg(unix)]
#[test]
fn the_approvals_file_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let f = fx("mode", 3600);
    let i = json!({"path": "src/a.rs"});
    f.approver(SECS).decide(&write(&i));
    let mode = std::fs::metadata(approvals_path(&f.log))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn the_log_sits_next_to_the_delegation_log() {
    assert_eq!(
        approvals_path(Path::new("/d/delegation/abc/delegation.jsonl")),
        Path::new("/d/delegation/abc/approvals.jsonl")
    );
}

#[test]
fn the_defaults_are_900_and_120_seconds() {
    let f = fx("defaults", 7200);
    let i = json!({"path": "src/a.rs"});
    assert_eq!(
        f.with("", f.params(&[], false)).decide(&write(&i)),
        Verdict::Deny
    );
    let e = f.entries().remove(0);
    assert_eq!((e.req.expires_at, e.req.level_secs), (T + 5 + 900, 120));
}

#[test]
fn a_consume_needs_the_childs_own_fingerprint_and_works_once() {
    let f = fx("consume", 3600);
    // The owner allows at the first nap and the session is cancelled at the
    // same moment, so the child stops before it consumes.
    let p = f.params(&[], false);
    let cancel = p.cancel.clone();
    f.on_nap({
        let f2 = f.clone();
        move |_, now| {
            f2.owner(Choice::Allow, now);
            cancel.cancel();
        }
    });
    let a = f.with(SECS, p);
    let i = json!({"path": "src/a.rs"});
    assert_eq!(a.decide(&write(&i)), Verdict::Deny);
    let id = f.entries()[0].req.req.clone();
    let fp = f.entries()[0].req.fingerprint.clone();
    let now = f.clock.load(SeqCst);
    assert_eq!(a.consume(&id, &"0".repeat(64), now), Verdict::Deny);
    assert!(f.entries()[0].consumed_at.is_none());
    assert_eq!(a.consume(&id, &fp, now), Verdict::Allow);
    assert!(f.entries()[0].consumed_at.is_some());
    assert_eq!(a.consume(&id, &fp, now), Verdict::Deny, "once");
}

#[path = "../../tests/unit/approver_scope_tests.rs"]
mod scope;
