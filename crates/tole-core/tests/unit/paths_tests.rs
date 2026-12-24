use super::*;

#[cfg(unix)]
fn p(s: &str) -> Option<PathBuf> {
    Some(PathBuf::from(s))
}

#[cfg(unix)]
#[test]
fn resolver_matrix() {
    // CODECORA_HOME set absolute wins over HOME / USERPROFILE.
    assert_eq!(
        resolve_root(Some("/cc"), Some("/home/u"), Some("/up")),
        p("/cc")
    );
    // Empty CODECORA_HOME counts as unset -> HOME.
    assert_eq!(
        resolve_root(Some(""), Some("/home/u"), None),
        p("/home/u/.codecora")
    );
    // Relative CODECORA_HOME is refused (no fall-through to HOME).
    assert_eq!(resolve_root(Some("rel/dir"), Some("/home/u"), None), None);
    // HOME only / USERPROFILE only.
    assert_eq!(
        resolve_root(None, Some("/home/u"), None),
        p("/home/u/.codecora")
    );
    assert_eq!(resolve_root(None, None, Some("/up")), p("/up/.codecora"));
    // HOME wins over USERPROFILE; empty HOME falls to USERPROFILE.
    assert_eq!(
        resolve_root(None, Some("/home/u"), Some("/up")),
        p("/home/u/.codecora")
    );
    assert_eq!(
        resolve_root(None, Some(""), Some("/up")),
        p("/up/.codecora")
    );
    // Relative HOME is refused.
    assert_eq!(resolve_root(None, Some("rel"), None), None);
    // Nothing set / all empty: unresolvable, never ".".
    assert_eq!(resolve_root(None, None, None), None);
    assert_eq!(resolve_root(Some(""), Some(""), Some("")), None);
}

#[cfg(unix)]
#[test]
fn env_wrappers_read_the_environment() {
    with_env(
        &[
            ("CODECORA_HOME", Some("/cc-env")),
            ("HOME", Some("/home/x")),
            ("USERPROFILE", None),
        ],
        || {
            assert_eq!(codecora_root(), p("/cc-env"));
            assert_eq!(tole_data_dir(), p("/cc-env/tole"));
        },
    );
    with_env(
        &[
            ("CODECORA_HOME", None),
            ("HOME", None),
            ("USERPROFILE", None),
        ],
        || {
            assert_eq!(codecora_root(), None);
            assert_eq!(tole_data_dir(), None);
        },
    );
}

/// #684: a file-tool jail that holds (or sits inside) the data dir is
/// refused; a sibling directory is not.
#[test]
fn jail_overlap_with_the_data_dir() {
    let base = crate::test_dir::TestDir::new("tole-paths-jail");
    let data = base.join(".codecora").join("tole");
    std::fs::create_dir_all(&data).unwrap();
    let project = base.join("project");
    std::fs::create_dir_all(&project).unwrap();
    assert!(jail_overlaps(&base, &data), "home holds the data dir");
    assert!(jail_overlaps(&base.join(".codecora"), &data));
    assert!(jail_overlaps(&data, &data));
    assert!(
        jail_overlaps(&data.join("cron"), &data),
        "inside the data dir"
    );
    assert!(!jail_overlaps(&project, &data));
    // A data dir that does not exist yet still counts.
    let fresh = base.join("fresh-home").join(".codecora").join("tole");
    assert!(jail_overlaps(&base.join("fresh-home"), &fresh));
    // A symlink into the data dir is followed.
    #[cfg(unix)]
    {
        let link = base.join("project-link");
        std::os::unix::fs::symlink(&data, &link).unwrap();
        assert!(jail_overlaps(&link, &data));
    }
    let _ = std::fs::remove_dir_all(&base);
}
