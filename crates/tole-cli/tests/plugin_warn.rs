//! `tole doctor` MCP server warnings (moved from the inline tests of
//! src/plugin/warn.rs; public API only, every assertion kept).
use std::collections::BTreeMap;
use tole_cli::plugin::warn::*;
use tole_core::plugin_lock::LockEntry;
use tole_core::sandbox::builtin_profile;
use tole_core::sandbox::{Availability, Mode, Policy};

fn cfg(name: &str, command: &str, args: &[&str]) -> Configured {
    Configured {
        name: name.into(),
        stdio: Some((command.into(), args.iter().map(|s| s.to_string()).collect())),
    }
}

fn entry(secrets: &[&str]) -> LockEntry {
    LockEntry {
        secrets: secrets.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

fn policy() -> Policy {
    Policy {
        mode: Mode::Required,
        profile_name: "server".into(),
        profile: builtin_profile("server").unwrap(),
        servers: Default::default(),
        skip: Vec::new(),
        max_servers: 4,
        idle_secs: 60,
    }
}

fn usable() -> Availability {
    Availability::Usable {
        bwrap: "/usr/bin/bwrap".into(),
        version: "0.9.0".into(),
    }
}

fn gone() -> Availability {
    Availability::Unavailable("no bwrap".into())
}

fn fp() -> Vec<String> {
    vec!["cora".into()]
}

#[test]
fn an_unpinned_launcher_is_reported_and_a_pinned_one_is_not() {
    let servers = [
        cfg("a", "npx", &["-y", "some-mcp"]),
        cfg("b", "npx", &["-y", "some-mcp@1.2.3"]),
        cfg("c", "docker", &["run", "-i", "img"]),
    ];
    let w = warnings(
        &BTreeMap::new(),
        &servers,
        &fp(),
        Some(&policy()),
        &usable(),
    );
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(w[0].contains("a: unpinned launcher") && w[1].contains("c: unpinned launcher"));
}

#[test]
fn a_third_party_server_without_a_sandbox_is_reported() {
    let servers = [cfg("third", "./srv", &[]), cfg("cora", "./cora", &[])];
    for (p, b) in [
        (None, usable()),
        (Some(policy()), gone()),
        (
            Some(Policy {
                mode: Mode::Off,
                ..policy()
            }),
            usable(),
        ),
    ] {
        let w = warnings(&BTreeMap::new(), &servers, &fp(), p.as_ref(), &b);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].contains("third:") && w[0].contains("no sandbox"),
            "{w:?}"
        );
    }
    // Wrapped: nothing to say. A skipped name is the owner's own.
    assert!(warnings(
        &BTreeMap::new(),
        &servers,
        &fp(),
        Some(&policy()),
        &usable()
    )
    .is_empty());
    let mut skip = policy();
    skip.skip.push("third".into());
    let skipped = [cfg("third", "./srv", &[])];
    let mut fp2 = fp();
    fp2.push("third".into());
    assert!(warnings(&BTreeMap::new(), &skipped, &fp2, Some(&skip), &usable()).is_empty());
    // A remote server has no process to sandbox.
    let remote = [Configured {
        name: "r".into(),
        stdio: None,
    }];
    assert!(warnings(&BTreeMap::new(), &remote, &fp(), None, &gone()).is_empty());
}

#[test]
fn broad_grants_are_reported_by_tier() {
    let mut lock = BTreeMap::new();
    lock.insert("third".to_string(), entry(&["A_KEY"]));
    lock.insert("cora".to_string(), entry(&["A_KEY", "B_KEY"]));
    lock.insert("wide".to_string(), entry(&["A", "B", "C", "D"]));
    lock.insert("none".to_string(), entry(&[]));
    let mut revoked = entry(&["X"]);
    revoked.revoked = true;
    lock.insert("gone".to_string(), revoked);
    let w = warnings(&lock, &[], &fp(), None, &gone());
    let names: Vec<&str> = w
        .iter()
        .map(|l| l.split(':').next().unwrap().trim())
        .collect();
    assert_eq!(names, vec!["! third", "! wide"], "{w:?}");
    assert!(w[1].contains("4 secret(s)"));
    // First-party with many secrets is broad too.
    lock.insert("cora".to_string(), entry(&["A", "B", "C", "D"]));
    assert!(warnings(&lock, &[], &fp(), None, &gone())
        .iter()
        .any(|l| l.contains("cora: broad grant")));
}
