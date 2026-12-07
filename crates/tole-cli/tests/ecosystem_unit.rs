//! Unit tests of the sibling-tool probes, moved out of `src/ecosystem.rs` (public API only).

use tole_cli::ecosystem::*;

#[test]
fn parses_the_version_output_of_both_siblings() {
    assert_eq!(
        parse_version("cora 0.19.0\nhttps://github.com/x"),
        Some((0, 19, 0))
    );
    assert_eq!(parse_version("uteke 0.21.1"), Some((0, 21, 1)));
    assert_eq!(parse_version("tool v1.2.3-rc1"), Some((1, 2, 3)));
    assert_eq!(parse_version("tool 1.2"), None);
    assert_eq!(parse_version("tool 1.2.3.4"), None);
    assert_eq!(parse_version(""), None);
}

#[test]
fn classifies_against_the_floor() {
    let s = SIBLINGS[1]; // uteke ≥ 0.21.1
    assert_eq!(classify(&s, None), Status::Missing);
    assert_eq!(
        classify(&s, Some("uteke 0.21.1")),
        Status::Supported((0, 21, 1))
    );
    assert_eq!(
        classify(&s, Some("uteke 0.22.0")),
        Status::Supported((0, 22, 0))
    );
    assert_eq!(
        classify(&s, Some("uteke 0.21.0")),
        Status::TooOld((0, 21, 0))
    );
    assert_eq!(
        classify(&s, Some("uteke dev build")),
        Status::Unknown("uteke dev build".into())
    );
}

#[test]
fn too_old_names_the_upgrade_command() {
    let s = SIBLINGS[0];
    let l = line(&s, &Status::TooOld((0, 18, 0)));
    assert!(
        l.contains("cora 0.18.0 is older than the supported 0.19.0"),
        "{l}"
    );
    assert!(l.contains("cargo install cora-code --locked"), "{l}");
    assert!(l.contains("tole setup cora"), "{l}");
}

#[test]
fn only_cora_has_a_setup_shortcut() {
    assert!(line(&SIBLINGS[0], &Status::Missing).contains("tole setup cora"));
    assert!(!line(&SIBLINGS[1], &Status::Missing).contains("tole setup"));
}

#[test]
fn store_move_warns_only_when_the_old_home_would_be_orphaned() {
    let root = std::env::temp_dir().join(format!("tole-eco-992-{}", std::process::id()));
    let home = root.join("home");
    let cc = root.join("cc");
    std::fs::create_dir_all(home.join(".codecora/uteke")).unwrap();
    std::fs::create_dir_all(&cc).unwrap();
    let (h, c) = (Some(home.as_path()), cc.to_str());
    let w = store_move_warning(c, None, h).expect("warns");
    assert!(w.contains("UTEKE_HOME="), "{w}");
    assert!(w.contains(&cc.join("uteke").display().to_string()), "{w}");
    // An owner UTEKE_HOME, no CODECORA_HOME, a relative one: silent.
    assert!(store_move_warning(c, Some("/x"), h).is_none());
    assert!(store_move_warning(None, None, h).is_none());
    assert!(store_move_warning(Some(""), None, h).is_none());
    assert!(store_move_warning(Some("rel"), None, h).is_none());
    // The new home exists: nothing is lost.
    std::fs::create_dir_all(cc.join("uteke")).unwrap();
    assert!(store_move_warning(c, None, h).is_none());
    // No old home to lose.
    let bare = root.join("bare");
    std::fs::create_dir_all(&bare).unwrap();
    std::fs::remove_dir_all(cc.join("uteke")).unwrap();
    assert!(store_move_warning(c, None, Some(bare.as_path())).is_none());
    let _ = std::fs::remove_dir_all(&root);
}
