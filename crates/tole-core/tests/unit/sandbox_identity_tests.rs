//! Unit tests of `sandbox::identity`, moved out of the module unchanged (size guard).

use super::*;
use crate::sandbox::builtin_profile;
use crate::test_dir::TestDir;

#[test]
fn the_hash_follows_every_grant_and_ignores_order_and_duplicates() {
    let dir = TestDir::new("tole-profile-hash");
    let (a, b) = (dir.join("a"), dir.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let base = builtin_profile("server").unwrap();
    let h = |f: &dyn Fn(&mut Profile)| {
        let mut p = base.clone();
        f(&mut p);
        p.hash()
    };
    let plain = base.hash();
    assert!(plain.starts_with("sha256:") && plain.len() == 71);
    assert_ne!(plain, h(&|p| p.network = Network::Host));
    assert_ne!(plain, h(&|p| p.workspace = Workspace::Write));
    assert_ne!(plain, h(&|p| p.read.push(a.clone())));
    assert_ne!(plain, h(&|p| p.write.push(a.clone())));
    // The same path as a read or a write grant is not the same grant.
    assert_ne!(
        h(&|p| p.read.push(a.clone())),
        h(&|p| p.write.push(a.clone()))
    );
    // Order and duplicates do not matter.
    assert_eq!(
        h(&|p| p.read = vec![a.clone(), b.clone()]),
        h(&|p| p.read = vec![b.clone(), a.clone(), a.clone()])
    );
    // `protect` narrows and is not a grant.
    assert_eq!(plain, h(&|p| p.protect.push(a.clone())));
}

#[cfg(unix)]
#[test]
fn a_link_that_now_points_elsewhere_changes_the_hash() {
    let dir = TestDir::new("tole-profile-link");
    let (a, b, link) = (dir.join("a"), dir.join("b"), dir.join("link"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::os::unix::fs::symlink(&a, &link).unwrap();
    let mut p = builtin_profile("server").unwrap();
    p.read = vec![link.clone()];
    let before = p.hash();
    // The resolved target is what is hashed ...
    let mut direct = p.clone();
    direct.read = vec![a.clone()];
    assert_eq!(before, direct.hash());
    // ... so a retargeted link is another grant.
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&b, &link).unwrap();
    assert_ne!(before, p.hash());
}

#[test]
fn a_policy_names_the_profile_a_server_runs_in_and_none_when_it_is_not_sandboxed() {
    let mut p = crate::sandbox::Policy {
        mode: crate::sandbox::Mode::Required,
        profile_name: "server".into(),
        profile: builtin_profile("server").unwrap(),
        servers: Default::default(),
        skip: vec!["mine".into()],
        max_servers: 4,
        idle_secs: 60,
    };
    let strict = crate::sandbox::ServerProfile {
        name: "strict".into(),
        profile: builtin_profile("strict").unwrap(),
    };
    p.servers.insert("tight".into(), strict.clone());
    let id = p.profile_id("any").unwrap();
    assert_eq!(id.name, "server");
    assert_eq!(id.hash, p.profile.hash());
    assert_eq!(p.profile_id("tight").unwrap().hash, strict.profile.hash());
    assert!(p.profile_id("mine").is_none());
    p.mode = crate::sandbox::Mode::Off;
    assert!(p.profile_id("any").is_none());
}
