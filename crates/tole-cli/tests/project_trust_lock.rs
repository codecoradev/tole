//! #1572: every change of the trust store is made under one lock, so a trust
//! recorded by another `tole` cannot bring a removed entry back.

mod common;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use common::TestDir;
use tole_cli::config::project_trust::{load_store, record, remove};
use tole_cli::config::user_edit::UserConfigLock;

#[test]
fn a_concurrent_trust_neither_undoes_an_untrust_nor_gets_lost() {
    let d = TestDir::new("trust-lock-threads");
    let store = d.path().join("tole/trusted-configs.json");
    let gone: Vec<PathBuf> = (0..20).map(|i| format!("/gone/{i}").into()).collect();
    for k in &gone {
        record(&store, k, "x = 1\n").unwrap();
    }
    std::thread::scope(|s| {
        for t in 0..3 {
            let store = &store;
            s.spawn(move || {
                for i in 0..20 {
                    record(store, Path::new(&format!("/new/{t}/{i}")), "y = 1\n").unwrap();
                }
            });
        }
        for k in &gone {
            assert!(remove(&store, k).unwrap(), "{}", k.display());
        }
    });
    let left = load_store(&store).unwrap().entries;
    assert!(!left.keys().any(|k| k.starts_with("/gone/")), "came back");
    assert_eq!(left.len(), 60, "a recorded trust was lost");
}

/// The store is read after the lock is taken, not before: what the holder
/// writes meanwhile is kept.
#[test]
fn a_waiting_trust_reads_what_the_lock_holder_wrote() {
    let d = TestDir::new("trust-lock-wait");
    let store = d.path().join("trusted-configs.json");
    record(&store, Path::new("/a"), "a\n").unwrap();
    let before = std::fs::read(&store).unwrap();
    record(&store, Path::new("/b"), "b\n").unwrap();
    let lock = UserConfigLock::acquire(&store).unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|s| {
        s.spawn(|| tx.send(record(&store, Path::new("/c"), "c\n")).unwrap());
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        // The holder removes /b, as an untrust would.
        std::fs::write(&store, &before).unwrap();
        drop(lock);
        rx.recv().unwrap().unwrap();
    });
    let keys: Vec<String> = load_store(&store).unwrap().entries.into_keys().collect();
    assert_eq!(keys, ["/a", "/c"]);
}

#[test]
fn removing_an_absent_entry_creates_nothing() {
    let d = TestDir::new("trust-lock-noop");
    let store = d.path().join("tole/trusted-configs.json");
    assert!(!remove(&store, Path::new("/a")).unwrap());
    assert!(!store.parent().unwrap().exists());
}
