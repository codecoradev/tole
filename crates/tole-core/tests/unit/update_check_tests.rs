//! Unit tests of `update_check`, moved out of the module unchanged (size guard).

use super::*;

#[test]
fn semver_compare() {
    assert!(is_newer("v0.7.0", "0.6.0"));
    assert!(is_newer("0.7.1", "0.7.0"));
    assert!(!is_newer("0.6.0", "0.6.0"));
    assert!(!is_newer("0.5.9", "0.6.0"));
    // unparsable fails closed (no false positives)
    assert!(!is_newer("nightly", "0.6.0"));
    assert!(!is_newer("v0.7.0-rc.1", "0.6.0"));
}

#[test]
fn banner_formats() {
    let info = UpdateInfo {
        latest: "v0.7.0".into(),
        current: "0.6.0".into(),
    };
    let b = info.banner();
    assert!(b.contains("0.7.0") && b.contains("0.6.0") && b.contains("tole upgrade"));
}

#[cfg(unix)]
#[test]
fn cache_path_follows_the_shared_resolver() {
    use crate::paths::with_env;
    with_env(
        &[("CODECORA_HOME", Some("/cc")), ("HOME", Some("/h"))],
        || {
            assert_eq!(
                cache_path(),
                Some(std::path::PathBuf::from("/cc/tole/update-cache.json"))
            );
        },
    );
    with_env(&[("CODECORA_HOME", None), ("HOME", Some("/h"))], || {
        assert_eq!(
            cache_path(),
            Some(std::path::PathBuf::from(
                "/h/.codecora/tole/update-cache.json"
            ))
        );
    });
    // Unresolvable (or relative) home: no cache path, never the cwd.
    with_env(
        &[
            ("CODECORA_HOME", Some("rel")),
            ("HOME", None),
            ("USERPROFILE", None),
        ],
        || assert_eq!(cache_path(), None),
    );
}
