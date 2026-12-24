//! #1572: a plugin lock is read again under the lock after the owner's answer,
//! so a revoke made in another terminal meanwhile is kept.
#![cfg(feature = "mcp")]

mod common;

use std::path::{Path, PathBuf};

use common::TestDir;
use tole_cli::config::user_edit::UserConfigLock;
use tole_cli::plugin::lock_edit::{edit, not_writable};
use tole_cli::plugin_cmd::{run, Ctx, PluginAction};
use tole_core::mcp::{Listed, McpServerConfig};
use tole_core::plugin_lock::{LockEntry, Lockfile};
use tole_core::sandbox::Availability;
use tole_core::secrets::SecretSet;

fn setup(tag: &str) -> (TestDir, PathBuf, PathBuf) {
    let d = TestDir::new(tag);
    let (user, ws) = (d.path().join("data/plugins.lock"), d.path().join("ws"));
    let mut lock = Lockfile::default();
    for name in ["a", "b"] {
        let entry = LockEntry {
            source: "stdio:true".into(),
            manifest_hash: format!("sha256:{name}"),
            secrets: vec!["KEY".into(), "OTHER".into()],
            ..LockEntry::default()
        };
        lock.servers.insert(name.into(), entry);
    }
    lock.save(&user).unwrap();
    lock.save(&Lockfile::project_path(&ws)).unwrap();
    (d, user, ws)
}

/// Runs `action` at a terminal; `ask` answers its question.
fn at_terminal(
    user: &Path,
    ws: &Path,
    action: PluginAction,
    ask: &mut dyn FnMut(&str) -> bool,
) -> Result<String, String> {
    let list = |_: &McpServerConfig| -> Result<Listed, String> { Err("not started".into()) };
    let probe_one = |_: &McpServerConfig, _: bool| -> Result<Listed, String> { Err("no".into()) };
    let mut ctx = Ctx {
        specs: Vec::new(),
        user: Some(user.to_path_buf()),
        workspace: ws.to_path_buf(),
        list: &list,
        interactive: true,
        ask,
        typed: &mut |_| String::new(),
        probe_one: &probe_one,
        secrets: SecretSet::default(),
        first_party: Vec::new(),
        sandbox: None,
        backend: Availability::Unavailable("test".into()),
        mcp_grants: Vec::new(),
        probe: false,
    };
    run(action, &mut ctx)
}

fn revoke(name: &str, project: bool, secret: Option<&str>) -> PluginAction {
    PluginAction::Revoke {
        name: name.into(),
        hash: None,
        project,
        secret: secret.map(Into::into),
    }
}

#[test]
fn a_revoke_made_while_another_one_asks_is_kept() {
    for project in [true, false] {
        for secret in [None, Some("KEY")] {
            let (_d, user, ws) = setup("plugin-lock-two-terminals");
            let mut ask = |_: &str| {
                at_terminal(&user, &ws, revoke("a", project, None), &mut |_| true).unwrap();
                true
            };
            at_terminal(&user, &ws, revoke("b", project, secret), &mut ask).unwrap();
            let path = if project {
                Lockfile::project_path(&ws)
            } else {
                user.clone()
            };
            let lock = Lockfile::load(&path).unwrap();
            assert!(lock.servers["a"].revoked, "project={project} {secret:?}");
            let b = &lock.servers["b"];
            match secret {
                None => assert!(b.revoked),
                Some(_) => assert_eq!(b.secrets, ["OTHER"]),
            }
        }
    }
}

#[test]
fn an_entry_that_changed_during_the_question_is_not_written() {
    let (_d, user, ws) = setup("plugin-lock-changed");
    let ledger = user.with_file_name(tole_core::plugin_lock::LEDGER_FILE);
    let changed = std::cell::RefCell::new(Vec::new());
    let mut ask = |_: &str| {
        let mut lock = Lockfile::load(&user).unwrap();
        lock.servers.get_mut("b").unwrap().manifest_hash = "sha256:new".into();
        lock.save(&user).unwrap();
        *changed.borrow_mut() = std::fs::read(&user).unwrap();
        true
    };
    let e = at_terminal(&user, &ws, revoke("b", false, None), &mut ask).unwrap_err();
    assert!(e.contains("changed while it was being reviewed"), "{e}");
    assert_eq!(std::fs::read(&user).unwrap(), *changed.borrow());
    assert!(!ledger.exists(), "nothing is recorded either");
}

#[test]
fn the_lock_is_held_until_the_caller_drops_it() {
    let (_d, user, _) = setup("plugin-lock-held");
    let wait = std::time::Duration::from_millis(50);
    let held = edit(Some(&user), &user, |_| Ok(())).unwrap();
    let busy = UserConfigLock::acquire_within(&user, wait).unwrap_err();
    assert!(!not_writable(&busy), "a held lock is never waved through");
    drop(held);
    UserConfigLock::acquire_within(&user, wait).unwrap();
}

/// A data directory that cannot be written does not stop a project revoke,
/// which only narrows; the user lock is never changed without the lock.
#[test]
#[cfg(target_os = "linux")]
fn only_a_project_lock_is_changed_without_a_writable_data_dir() {
    let (_d, user, ws) = setup("plugin-lock-ro");
    // Nobody, root included, can create a file here.
    let ro = Path::new("/sys/kernel/plugins.lock");
    let e = UserConfigLock::acquire(ro).unwrap_err();
    assert!(not_writable(&e), "{e:#}");
    let project = Lockfile::project_path(&ws);
    let drop_a = |l: &mut Lockfile| {
        l.servers.remove("a");
        Ok(())
    };
    assert!(edit(Some(ro), &project, drop_a).unwrap().is_none());
    assert!(!Lockfile::load(&project).unwrap().servers.contains_key("a"));
    assert!(edit(Some(ro), ro, drop_a).is_err());
    assert!(Lockfile::load(&user).unwrap().servers.contains_key("a"));
}
