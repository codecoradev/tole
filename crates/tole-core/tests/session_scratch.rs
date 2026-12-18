//! The managed session scratch directory (#1491): creation, confinement of
//! every removal, the orphan sweep and the scope that cleans up on drop.
#![cfg(unix)]

#[path = "support/test_dir.rs"]
mod test_dir;

use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, SystemTime};
use test_dir::TestDir;
use tole_core::scratch::{self, SessionScope};

fn age(dir: &std::path::Path, by: Duration) {
    let f = std::fs::File::open(dir).unwrap();
    f.set_modified(SystemTime::now() - by).unwrap();
}

#[test]
fn id_rule_matches_the_session_stores() {
    for ok in ["s-1", "Mission_9-a", &"a".repeat(64)] {
        assert!(scratch::valid_id(ok), "{ok}");
    }
    for bad in [
        "",
        "..",
        ".",
        "a/b",
        "a\\b",
        "../x",
        "a b",
        "é",
        &"a".repeat(65),
    ] {
        assert!(!scratch::valid_id(bad), "{bad:?}");
    }
}

#[test]
fn ensure_makes_a_private_directory_and_is_idempotent() {
    let t = TestDir::new("scr-ensure");
    let root = t.join("data").join("scratch");
    let dir = scratch::ensure_in(&root, "s-1").unwrap();
    assert!(dir.is_dir() && dir.ends_with("scratch/s-1"));
    for p in [&root, &dir] {
        assert_eq!(
            p.metadata().unwrap().permissions().mode() & 0o077,
            0,
            "{p:?}"
        );
    }
    assert_eq!(scratch::ensure_in(&root, "s-1").unwrap(), dir);
}

#[test]
fn ensure_refuses_odd_ids_links_and_files() {
    let t = TestDir::new("scr-odd");
    let root = t.join("scratch");
    assert!(scratch::ensure_in(&root, "../x").is_err());
    assert!(scratch::ensure_in(&root, "").is_err());
    std::fs::create_dir_all(&root).unwrap();
    let victim = t.join("victim");
    std::fs::create_dir(&victim).unwrap();
    std::os::unix::fs::symlink(&victim, root.join("linked")).unwrap();
    assert!(scratch::ensure_in(&root, "linked").is_err());
    std::fs::write(root.join("afile"), "x").unwrap();
    assert!(scratch::ensure_in(&root, "afile").is_err());
    // A scratch root that is itself a link is refused.
    let t2 = t.join("data2");
    std::fs::create_dir(&t2).unwrap();
    std::os::unix::fs::symlink(&victim, t2.join("scratch")).unwrap();
    assert!(scratch::ensure_in(&t2.join("scratch"), "s-1").is_err());
    assert!(std::fs::read_dir(&victim).unwrap().next().is_none());
}

#[test]
fn remove_deletes_the_tree_but_never_follows_a_link() {
    let t = TestDir::new("scr-remove");
    let root = t.join("scratch");
    let dir = scratch::ensure_in(&root, "s-1").unwrap();
    std::fs::create_dir_all(dir.join("a/b")).unwrap();
    std::fs::write(dir.join("a/b/f"), "x").unwrap();
    // A link inside the tree to an outside directory: the link goes, not the target.
    let outside = t.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("keep"), "x").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("a/out")).unwrap();
    assert!(scratch::remove_in(&root, "s-1").unwrap());
    assert!(!dir.exists());
    assert!(outside.join("keep").exists());
    assert!(!scratch::remove_in(&root, "s-1").unwrap(), "already gone");
}

#[test]
fn remove_refuses_a_link_in_place_of_the_session_dir_and_a_linked_root() {
    let t = TestDir::new("scr-rm-link");
    let root = t.join("scratch");
    std::fs::create_dir(&root).unwrap();
    let victim = t.join("victim");
    std::fs::create_dir(&victim).unwrap();
    std::fs::write(victim.join("keep"), "x").unwrap();
    std::os::unix::fs::symlink(&victim, root.join("s-1")).unwrap();
    assert!(scratch::remove_in(&root, "s-1").is_err());
    assert!(victim.join("keep").exists());
    for bad in ["..", "../victim", "a/b", ""] {
        assert!(scratch::remove_in(&root, bad).is_err(), "{bad:?}");
    }
    let linked_root = t.join("lroot");
    std::os::unix::fs::symlink(&root, &linked_root).unwrap();
    assert!(scratch::remove_in(&linked_root, "s-1").is_err());
    assert!(victim.join("keep").exists());
}

#[test]
fn sweep_removes_only_idle_session_directories() {
    let t = TestDir::new("scr-sweep");
    let root = t.join("scratch");
    let ttl = Duration::from_secs(3600);
    let old = scratch::ensure_in(&root, "s-old").unwrap();
    let fresh = scratch::ensure_in(&root, "s-fresh").unwrap();
    let keep = scratch::ensure_in(&root, "s-keep").unwrap();
    std::fs::write(old.join("junk"), "x").unwrap();
    age(&old, ttl * 2);
    age(&keep, ttl * 2);
    // Things that are not a session directory stay, however old.
    let outside = t.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("s-link")).unwrap();
    std::fs::write(root.join("s-file"), "x").unwrap();
    std::fs::create_dir(root.join("odd name")).unwrap();
    age(&root.join("odd name"), ttl * 2);
    let n = scratch::sweep_in(&root, ttl, SystemTime::now(), Some("s-keep"));
    assert_eq!(n, 1);
    assert!(!old.exists() && fresh.exists() && keep.exists());
    assert!(outside.exists() && root.join("s-file").exists() && root.join("odd name").exists());
    // No root, no panic.
    assert_eq!(
        scratch::sweep_in(&t.join("none"), ttl, SystemTime::now(), None),
        0
    );
}

#[test]
fn a_scope_makes_the_directory_lazily_and_removes_it_when_dropped() {
    let t = TestDir::new("scr-scope");
    let root = t.join("scratch");
    let scope = SessionScope::with_root(root.clone());
    assert_eq!(scope.scratch_dir(), None, "no session yet");
    assert!(!root.exists(), "nothing is created before it is asked for");
    scope.set_session("s-9");
    let dir = scope.scratch_dir().unwrap();
    assert!(dir.is_dir());
    assert_eq!(scope.scratch_dir().unwrap(), dir);
    drop(scope);
    assert!(!dir.exists(), "removed with the session's registry");
    assert!(root.is_dir(), "only the session's own directory goes");
}

#[test]
fn a_scope_sweeps_a_crashed_sessions_directory_once() {
    let t = TestDir::new("scr-orphan");
    let root = t.join("scratch");
    let orphan = scratch::ensure_in(&root, "s-crashed").unwrap();
    std::fs::write(orphan.join("left"), "x").unwrap();
    age(&orphan, scratch::ORPHAN_TTL + Duration::from_secs(60));
    let young = scratch::ensure_in(&root, "s-other-live").unwrap();
    let scope = SessionScope::with_root(root);
    scope.set_session("s-new");
    let mine = scope.scratch_dir().unwrap();
    assert!(!orphan.exists(), "the orphan is swept");
    assert!(young.exists() && mine.exists());
}

#[test]
fn a_scope_that_cannot_make_its_directory_says_none() {
    let t = TestDir::new("scr-none");
    let root = t.join("scratch");
    std::fs::write(&root, "a file where the root should be").unwrap();
    let scope = SessionScope::with_root(root.clone());
    scope.set_session("s-1");
    assert_eq!(scope.scratch_dir(), None);
    drop(scope);
    assert!(root.is_file(), "a refused root is not touched on drop");
}
