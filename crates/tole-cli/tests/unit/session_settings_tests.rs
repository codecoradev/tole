//! `config::session_settings` (a child module, kept in `tests/unit` for the size guard).

use super::*;
use tole_core::storage::JsonlStorage;

fn storage(tag: &str) -> (JsonlStorage, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "tole-settings-{tag}-{}-{:x}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    (JsonlStorage::create(&dir, "s", None).unwrap(), dir)
}

#[test]
fn labels_are_trimmed_bounded_and_free_of_control_characters() {
    assert_eq!(clean_label("name", "  fix parser  ").unwrap(), "fix parser");
    for bad in ["", "   ", "a\nb", "a\u{7}b", &"x".repeat(121)] {
        assert_eq!(
            clean_label("name", bad),
            Err("invalid name".to_string()),
            "{bad:?}"
        );
    }
    assert!(
        clean_label("name", &"x".repeat(120)).is_ok(),
        "120 chars is the limit"
    );
}

#[test]
fn the_model_is_stored_where_the_readers_look_and_bad_ids_write_nothing() {
    let (mut s, dir) = storage("model");
    set_model(&mut s, "  gpt-x  ").unwrap();
    assert_eq!(crate::turn_runner::session_model(&s, "default"), "gpt-x");
    let before = s.entries().len() + s.last_seq() as usize;
    assert!(set_model(&mut s, "bad\nid").is_err());
    assert_eq!(
        s.last_seq() as usize + s.entries().len(),
        before,
        "nothing written"
    );
    // ACP validates against its own model list, then writes as given.
    write_model(&mut s, "from-the-list").unwrap();
    assert_eq!(
        crate::turn_runner::session_model(&s, "default"),
        "from-the-list"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn effort_is_validated_canonicalised_and_clearable() {
    let (mut s, dir) = storage("effort");
    assert_eq!(
        crate::turn_runner::session_effort(&s, Some("low")),
        Some("low".into())
    );
    set_effort(&mut s, Some(" HIGH ")).unwrap();
    assert_eq!(
        crate::turn_runner::session_effort(&s, Some("low")),
        Some("high".into())
    );
    let err = set_effort(&mut s, Some("ultra")).unwrap_err();
    assert!(err.contains("invalid reasoning effort"), "{err}");
    assert_eq!(
        crate::turn_runner::session_effort(&s, Some("low")),
        Some("high".into()),
        "a rejected level changes nothing"
    );
    set_effort(&mut s, None).unwrap();
    assert_eq!(
        crate::turn_runner::session_effort(&s, Some("low")),
        Some("low".into()),
        "cleared: back to the process default"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_name_register_renames_and_a_bad_name_is_refused() {
    let (mut s, dir) = storage("name");
    assert_eq!(s.session_name(), None);
    set_name(&mut s, " release notes ").unwrap();
    assert_eq!(s.session_name(), Some("release notes"));
    assert!(set_name(&mut s, "").is_err());
    assert_eq!(s.session_name(), Some("release notes"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_compaction_request_is_a_durable_pending_flag() {
    let (mut s, dir) = storage("compact");
    assert!(!tole_core::compaction::overflow_pending(&s));
    request_compaction(&mut s).unwrap();
    assert!(tole_core::compaction::overflow_pending(&s));
    let _ = std::fs::remove_dir_all(dir);
}
