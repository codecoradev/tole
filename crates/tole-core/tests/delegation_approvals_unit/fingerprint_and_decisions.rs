//! The fingerprint, the chain and who decides. (moved out of `src/`, #1249).

use super::support::*;
use serde_json::{json, Value};
use tole_core::delegation_approvals::*;
use tole_core::ledger::LedgerStore;
use tole_core::tool::Risk;

#[test]
fn fingerprint_binds_every_field_and_ignores_key_order() {
    let i = json!({"a": 1, "b": {"y": 1, "z": 2}});
    let base = fingerprint("n", "s", "t", &i, Some("p"), "/w");
    assert!(is_hex64(&base));
    let reordered = json!({"b": {"z": 2, "y": 1}, "a": 1});
    assert_eq!(
        base,
        fingerprint("n", "s", "t", &reordered, Some("p"), "/w")
    );
    let other = json!({"a": 2, "b": {"y": 1, "z": 2}});
    for (name, f) in [
        ("node", fingerprint("m", "s", "t", &i, Some("p"), "/w")),
        ("session", fingerprint("n", "x", "t", &i, Some("p"), "/w")),
        ("tool", fingerprint("n", "s", "u", &i, Some("p"), "/w")),
        ("input", fingerprint("n", "s", "t", &other, Some("p"), "/w")),
        ("target", fingerprint("n", "s", "t", &i, Some("q"), "/w")),
        ("no target", fingerprint("n", "s", "t", &i, None, "/w")),
        ("workspace", fingerprint("n", "s", "t", &i, Some("p"), "/x")),
    ] {
        assert_ne!(base, f, "{name} must change the fingerprint");
    }
    // A field boundary cannot be shifted.
    let a = fingerprint("ab", "c", "t", &i, None, "/w");
    assert_ne!(a, fingerprint("a", "bc", "t", &i, None, "/w"));
}

#[test]
fn an_unknown_field_on_a_decision_is_not_a_decision() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let rec = decide_rec(&f, &id("a"), mid(&f), Choice::Allow, Via::Tool, T + 1);
    let mut v: Value = serde_json::from_str(&rec.to_line()).unwrap();
    v["by_owner"] = json!(true);
    f.store.append(format!("{v}\n").as_bytes()).unwrap();
    f.a.refresh(&f.d).unwrap();
    assert!(f.a.state().entry(&id("a")).unwrap().decision.is_none());
    assert_eq!(f.a.state().rejected, 1);
}

#[test]
fn the_chain_is_read_from_the_tree_and_recorded() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let r = &f.a.state().entry(&id("a")).unwrap().req;
    let want = [(f.mid.clone(), 1), ("g".to_string(), 0)];
    for (l, (node, depth)) in r.chain.iter().zip(want) {
        assert_eq!((l.node.clone(), l.depth, l.skipped), (node, depth, None));
    }
    assert_eq!(r.chain.len(), 2);
}

#[test]
fn levels_that_cannot_decide_are_skipped_with_a_reason() {
    let call = |f: &Fx| skips(&req_at(f, "a", T, |_| {}));
    // No delegate_decide grant at the middle level.
    let f = fx(&["write_file", "delegate_decide"], &["write_file"]);
    assert_eq!(call(&f), [Some(Skip::NoDecideTool), None]);
    // A grant but no write_file of its own: outside its authority.
    let f = fx(&["write_file", "delegate_decide"], &["delegate_decide"]);
    assert_eq!(call(&f), [Some(Skip::OutsideAuthority), None]);
    // A deny of the root is inherited by every level: nobody can allow.
    let f = fx(
        &["write_file", "delegate_decide", "!write_file"],
        &["write_file", "delegate_decide"],
    );
    assert_eq!(call(&f), [Some(Skip::OutsideAuthority); 2]);
    // An always-owner request skips every agent level.
    let f = std_fx();
    let r = req_at(&f, "a", T, |r| r.secrets = true);
    assert_eq!(skips(&r), [Some(Skip::OwnerOnly); 2]);
}

#[test]
fn the_always_owner_table() {
    let f = std_fx();
    let class = |mutate: fn(&mut Request)| owner_only_class(&req_at(&f, "a", T, mutate));
    assert_eq!(class(|_| {}), None);
    type M = fn(&mut Request);
    let table: [(&str, M, OwnerOnly); 16] = [
        (
            "secret-bound tool",
            |r| r.secrets = true,
            OwnerOnly::Secrets,
        ),
        (
            "protected target",
            |r| r.protected = true,
            OwnerOnly::Protected,
        ),
        (
            "cron tool",
            |r| r.tool = "cron_add".into(),
            OwnerOnly::Protected,
        ),
        (
            "trust tool",
            |r| r.tool = "config_trust".into(),
            OwnerOnly::Protected,
        ),
        (
            "approve tool",
            |r| r.tool = "plugin_approve".into(),
            OwnerOnly::Protected,
        ),
        (
            "mcp tool",
            |r| r.origin = Origin::Mcp,
            OwnerOnly::ExternalEffect,
        ),
        (
            "plugin tool",
            |r| r.origin = Origin::Plugin,
            OwnerOnly::ExternalEffect,
        ),
        (
            "skill tool",
            |r| r.origin = Origin::Skill,
            OwnerOnly::ExternalEffect,
        ),
        ("truncated", |r| r.truncated = true, OwnerOnly::Oversized),
        (
            "no target",
            |r| r.target = None,
            OwnerOnly::OutsideWorkspace,
        ),
        (
            "dot dot",
            |r| r.target = Some("../x".into()),
            OwnerOnly::OutsideWorkspace,
        ),
        (
            "absolute",
            |r| r.target = Some("/etc/passwd".into()),
            OwnerOnly::OutsideWorkspace,
        ),
        (
            "git hook",
            |r| r.target = Some(".git/hooks/pre-commit".into()),
            OwnerOnly::OutsideWorkspace,
        ),
        (
            "build file",
            |r| r.target = Some("Makefile".into()),
            OwnerOnly::OutsideWorkspace,
        ),
        (
            "ci file",
            |r| r.target = Some(".github/workflows/ci.yml".into()),
            OwnerOnly::OutsideWorkspace,
        ),
        (
            "script",
            |r| r.target = Some("run.sh".into()),
            OwnerOnly::OutsideWorkspace,
        ),
    ];
    for (name, m, want) in table {
        assert_eq!(class(m), Some(want), "{name}");
    }
    // A command has no path target.
    let cmd = |r: &mut Request| {
        r.tool = "run_command".into();
        r.target = None;
    };
    assert_eq!(class(cmd), None);
}

#[test]
fn a_level_decides_only_within_its_own_list() {
    let f = std_fx();
    let r = req_at(&f, "a", T, |_| {});
    let yes = |allow: &[&str], r: &Request| level_may_decide(&s(allow), r);
    assert!(yes(&["write_file"], &r));
    assert!(yes(&["write_*"], &r));
    assert!(yes(&["write_file@workspace"], &r));
    assert!(!yes(&[], &r));
    assert!(!yes(&["edit_file"], &r));
    assert!(!yes(&["write_file", "!write_file"], &r), "deny wins");
    assert!(!yes(&["!write_file", "write_file"], &r), "deny wins");
    // The workspace guard holds even under a bare allow.
    let hook = req_at(&f, "b", T, |r| r.target = Some(".git/hooks/x".into()));
    assert!(!yes(&["write_file"], &hook));
    let none = req_at(&f, "c", T, |r| r.target = None);
    assert!(!yes(&["write_file"], &none));
    // Only a Write can be decided by a level.
    let d = req_at(&f, "d", T, |r| r.risk = Risk::Destructive);
    assert!(!yes(&["write_file"], &d));
    // A command has no path: a bare tool allow is not enough.
    let cmd = req_at(&f, "e", T, |r| {
        r.tool = "run_command".into();
        r.target = None;
        r.input = json!({"command": "cargo test"});
    });
    assert!(!yes(&["run_command"], &cmd));
    #[cfg(feature = "shell-tools")]
    {
        assert!(yes(&["run_command:cargo test"], &cmd));
        assert!(!yes(&["run_command:git status"], &cmd));
    }
}

#[test]
fn the_first_valid_decision_wins_in_both_orders() {
    for (first, second) in [(Choice::Allow, Choice::Deny), (Choice::Deny, Choice::Allow)] {
        let mut f = std_fx();
        ask(&mut f, "a", T).unwrap();
        decide_mid(&mut f, &id("a"), first, T + 1).unwrap();
        // A second valid decision (the owner may always decide) loses.
        let e = decide(&mut f, &id("a"), By::Owner, second, T + 2);
        assert_eq!(refusal(e), Refusal::RaceLost);
        let late = decide_rec(&f, &id("a"), By::Owner, second, Via::Serve, T + 3);
        forge(&mut f, &late);
        let e = f.a.state().entry(&id("a")).unwrap();
        assert_eq!(e.decision.as_ref().unwrap().verdict, first);
        assert_eq!(e.race_lost, 1);
    }
    // The owner first, then the level.
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    decide(&mut f, &id("a"), By::Owner, Choice::Deny, T + 1).unwrap();
    let e = decide_mid(&mut f, &id("a"), Choice::Allow, T + 2);
    assert_eq!(refusal(e), Refusal::RaceLost);
    assert_eq!(status(&f, &id("a"), T + 3), Status::Denied);
}

#[test]
fn only_the_current_level_decides() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let e = decide(&mut f, &id("a"), root(), Choice::Allow, T + 1);
    assert_eq!(
        refusal(e),
        Refusal::NotCurrentLevel,
        "grandparent too early"
    );
    let wrong_level = By::Agent {
        node: f.mid.clone(),
        level: 2,
    };
    let e = decide(&mut f, &id("a"), wrong_level, Choice::Allow, T + 1);
    assert_eq!(refusal(e), Refusal::NotCurrentLevel);
    let own = By::Agent {
        node: f.kid.clone(),
        level: 1,
    };
    let e = decide(&mut f, &id("a"), own, Choice::Allow, T + 1);
    assert_eq!(
        refusal(e),
        Refusal::NotCurrentLevel,
        "never its own request"
    );
    // After the window the parent is no longer current; the root is.
    let e = decide_mid(&mut f, &id("a"), Choice::Allow, T + 120);
    assert_eq!(refusal(e), Refusal::NotCurrentLevel);
    decide(&mut f, &id("a"), root(), Choice::Allow, T + 120).unwrap();
    assert_eq!(status(&f, &id("a"), T + 121), Status::Allowed);
}

#[test]
fn a_skipped_level_never_decides_and_costs_no_time() {
    // The middle level has no grant: the root is current from the start.
    let mut f = fx(&["write_file", "delegate_decide"], &["write_file"]);
    ask(&mut f, "a", T).unwrap();
    assert_eq!(status(&f, &id("a"), T), Status::Pending { level: Some(1) });
    let e = decide_mid(&mut f, &id("a"), Choice::Allow, T + 1);
    assert_eq!(refusal(e), Refusal::NotCurrentLevel);
    assert_eq!(
        status(&f, &id("a"), T + 119),
        Status::Pending { level: Some(1) }
    );
    assert_eq!(
        status(&f, &id("a"), T + 120),
        Status::Pending { level: None }
    );
    // An always-owner request is the owner's from the start.
    let mut f = std_fx();
    let r = req_at(&f, "b", T, |r| r.secrets = true);
    f.a.append(&f.d, Record::Request(r)).unwrap();
    assert_eq!(status(&f, &id("b"), T), Status::Pending { level: None });
    let e = decide_mid(&mut f, &id("b"), Choice::Allow, T + 1);
    assert_eq!(refusal(e), Refusal::NotCurrentLevel);
    decide(&mut f, &id("b"), By::Owner, Choice::Allow, T + 1).unwrap();
}

#[test]
fn the_owner_decides_through_an_owner_surface_only() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let r = f.a.append(
        &f.d,
        decide_rec(&f, &id("a"), By::Owner, Choice::Allow, Via::Tool, T + 1),
    );
    assert_eq!(refusal(r), Refusal::BadVia);
    let r = f.a.append(
        &f.d,
        decide_rec(&f, &id("a"), mid(&f), Choice::Allow, Via::Cli, T + 1),
    );
    assert_eq!(refusal(r), Refusal::BadVia);
    // Any time while pending, even before the parent's window ends.
    decide(&mut f, &id("a"), By::Owner, Choice::Allow, T + 1).unwrap();
}

#[test]
fn a_decision_is_bound_to_the_request_fingerprint() {
    let mut f = std_fx();
    ask(&mut f, "a", T).unwrap();
    let mut rec = decide_rec(&f, &id("a"), mid(&f), Choice::Allow, Via::Tool, T + 1);
    if let Record::Decide { fingerprint, .. } = &mut rec {
        *fingerprint = "0".repeat(64);
    }
    assert_eq!(refusal(f.a.append(&f.d, rec.clone())), Refusal::Fingerprint);
    forge(&mut f, &rec);
    assert!(f.a.state().entry(&id("a")).unwrap().decision.is_none());
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
