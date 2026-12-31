use super::*;

/// #595: the stored document never carries a known secret value.
#[cfg(unix)]
#[test]
fn document_markdown_is_redacted_before_it_leaves_the_process() {
    let dir = crate::test_dir::TestDir::new("tole-uteke-595");
    let bin = dir.join("uteke");
    let stored = dir.join("stored.md");
    crate::test_dir::write_executable(
        &bin,
        format!(
            "#!/bin/sh
cat > {}
echo ok
",
            stored.display()
        ),
    );
    let secrets = crate::secrets::SecretSet::collect(
        [(
            "TOLE_TEST_DOC_TOKEN".to_string(),
            "doc-secret-0123456".to_string(),
        )],
        std::iter::empty(),
    );
    let mut t = UtekeDocumentTool::new(None).with_secrets(&secrets);
    t.bin = bin.display().to_string();
    t.execute(json!({"slug": "notes", "markdown": "# Notes\nkey: doc-secret-0123456\n"}))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&stored).unwrap(),
        "# Notes\nkey: «TOLE_TEST_DOC_TOKEN»\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fake uteke that logs its argv, one call per line, and stdin.
#[cfg(unix)]
fn fake_uteke(tag: &str, exit: i32) -> (UtekeDocumentTool, crate::test_dir::TestDir) {
    let dir = crate::test_dir::TestDir::new(&format!("tole-uteke-576-{tag}"));
    let bin = dir.join("uteke");
    let d = dir.display();
    crate::test_dir::write_executable(
        &bin,
        format!(
            "#!/bin/sh\necho \"$*\" >> {d}/argv.log\ncat > /dev/null\n\
                 [ {exit} -ne 0 ] && echo 'parent not found: nope' >&2\nexit {exit}\n"
        ),
    );
    let mut t = UtekeDocumentTool::new(None);
    t.bin = bin.display().to_string();
    (t, dir)
}

#[cfg(unix)]
#[test]
fn document_passes_parent_to_the_cli_only_when_given() {
    let (t, dir) = fake_uteke("argv", 0);
    t.execute(json!({"slug": "goal-1-r1", "markdown": "# r1", "parent": "goal-1"}))
        .unwrap();
    t.execute(json!({"slug": "plain", "markdown": "# p"}))
        .unwrap();
    t.execute(json!({"slug": "blank", "markdown": "# b", "parent": "  "}))
        .unwrap();
    let log = std::fs::read_to_string(dir.join("argv.log")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(
        lines,
        [
            "doc create goal-1-r1 --parent goal-1 --file -",
            "doc create plain --file -",
            "doc create blank --file -",
        ]
    );
    let out = t
        .execute(json!({"slug": "goal-2", "markdown": "# g", "parent": "goal-1"}))
        .unwrap();
    assert_eq!(out["parent"], "goal-1");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn document_rejects_a_bad_parent_before_any_spawn() {
    let (t, dir) = fake_uteke("bad", 0);
    for bad in ["--json", "-x", "has space", "a/b", "a_b", "ünï"] {
        let err = t
            .execute(json!({"slug": "ok", "markdown": "# x", "parent": bad}))
            .unwrap_err();
        assert!(err.contains("parent must be"), "{bad}: {err}");
    }
    assert!(!dir.join("argv.log").exists(), "nothing was spawned");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn document_surfaces_the_cli_error_for_an_unknown_parent_unchanged() {
    let (t, dir) = fake_uteke("unknown", 2);
    let err = t
        .execute(json!({"slug": "child", "markdown": "# c", "parent": "nope"}))
        .unwrap_err();
    assert!(err.contains("parent not found: nope"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn document_describe_shows_the_parent_and_the_spec_offers_it() {
    let t = UtekeDocumentTool::new(Some("ops".into()));
    assert_eq!(
        t.describe(&json!({"slug": "goal-1-r1", "parent": "goal-1"})),
        "uteke doc create goal-1-r1 under goal-1 (linked to room ops)"
    );
    let t = UtekeDocumentTool::new(None);
    assert_eq!(
        t.describe(&json!({"slug": "x", "parent": "p"})),
        "uteke doc create x under p (unlinked)"
    );
    assert_eq!(
        t.describe(&json!({"slug": "x", "parent": " "})),
        "uteke doc create x (unlinked)"
    );
    assert!(t.spec().unwrap()["properties"]["parent"].is_object());
}

#[test]
fn recall_classified_readonly() {
    assert_eq!(UtekeRecallTool::new().risk(), Risk::ReadOnly);
}

#[test]
fn recall_name_is_recall() {
    // B5: the tool name matches the verb it performs.
    assert_eq!(UtekeRecallTool::new().name(), "uteke_recall");
}

#[test]
fn document_classified_write() {
    let t = UtekeDocumentTool::new(None);
    assert_eq!(t.risk(), Risk::Write);
}

#[test]
fn document_rejects_bad_slug() {
    let t = UtekeDocumentTool::new(None);
    // Flag injection via slug must be rejected before any spawn.
    let err = t
        .execute(json!({"slug": "--json", "markdown": "# x"}))
        .unwrap_err();
    assert!(err.contains("not start with a hyphen"), "{err}");
}

#[test]
fn document_rejects_bad_room() {
    let t = UtekeDocumentTool::new(None);
    let err = t
        .execute(json!({"slug": "ok-slug", "markdown": "# x", "room": "bad room"}))
        .unwrap_err();
    assert!(
        err.contains("not starting with a hyphen") || err.contains("[a-zA-Z0-9-_]"),
        "{err}"
    );
}

#[test]
fn document_room_grammar_boundary() {
    // Refused ids fail before any spawn, so this never touches a store.
    let t = UtekeDocumentTool::new(None);
    for bad in [
        "-x",
        "--json",
        "foo:bar:baz",
        "Project:x",
        "project:X",
        ":x",
        "x:",
        "-a:b",
        "a b:c",
    ] {
        let err = t
            .execute(json!({"slug": "ok-slug", "markdown": "# x", "room": bad}))
            .unwrap_err();
        assert!(err.contains("category:title form"), "{bad}: {err}");
    }
    let long = format!("a:{}", "b".repeat(63));
    let err = t
        .execute(json!({"slug": "ok-slug", "markdown": "# x", "room": long}))
        .unwrap_err();
    assert!(err.contains("category:title form"), "{err}");
    // Accepted ids are pinned through validate_room_id (room_validator_grammar):
    // executing one would spawn uteke against the real store.
}

#[test]
fn document_requires_slug_and_markdown() {
    let t = UtekeDocumentTool::new(None);
    assert!(t.execute(json!({"markdown": "# x"})).is_err());
    assert!(t.execute(json!({"slug": "x"})).is_err());
    assert!(t.execute(json!({"slug": "x", "markdown": "  "})).is_err());
}

#[test]
fn document_describe_shows_room() {
    let t = UtekeDocumentTool::new(Some("tole-dev".into()));
    let d = t.describe(&json!({"slug": "retro-b1"}));
    assert!(d.contains("tole-dev"), "{d}");
    let t2 = UtekeDocumentTool::new(None);
    let d2 = t2.describe(&json!({"slug": "retro-b1", "room": "ops"}));
    assert!(d2.contains("ops"), "{d2}");
}
