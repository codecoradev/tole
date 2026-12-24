use super::*;

#[test]
fn namespace_sanitized_for_argv_safety() {
    assert_eq!(sanitize_namespace("tole"), "tole");
    assert_eq!(sanitize_namespace("my repo.v2"), "my_repo.v2");
    assert_eq!(sanitize_namespace("-evil"), "_-evil");
    assert_eq!(sanitize_namespace("a/b c"), "a_b_c");
}

#[test]
fn cwd_namespace_follows_repo_convention() {
    let dir = std::env::temp_dir().join("tole-memory-ns-test");
    let cfg = MemoryConfig::for_cwd("uteke", &dir);
    assert_eq!(cfg.room, "repo-tole-memory-ns-test");
    assert_eq!(cfg.limit, 3);
    // Root (no basename) falls back, never panics.
    let cfg_root = MemoryConfig::for_cwd("uteke", std::path::Path::new("/"));
    assert_eq!(cfg_root.room, "repo-default");
}

#[test]
fn recall_block_empty_when_no_hits() {
    let cfg = MemoryConfig {
        bin: "uteke".into(),
        room: "repo-x".into(),
        limit: 3,
    };
    assert_eq!(format_recall_block(&cfg, &[]), "");
}

#[test]
fn recall_block_is_fenced_and_ordered() {
    let cfg = MemoryConfig {
        bin: "uteke".into(),
        room: "repo-tole".into(),
        limit: 3,
    };
    let hits = vec![
        RecallHit {
            score: 0.91,
            content: "decision: state machine stays synchronous".into(),
        },
        RecallHit {
            score: 0.72,
            content: "namespace convention is repo-<name>".into(),
        },
    ];
    let block = format_recall_block(&cfg, &hits);
    assert!(block.contains("[recalled memory · uteke room repo-tole"));
    assert!(block.contains("1. (0.91) decision: state machine"));
    assert!(block.contains("2. (0.72) namespace convention"));
    assert!(block.ends_with("[end recalled memory]"));
}

#[test]
fn recall_block_truncates_long_content() {
    let cfg = MemoryConfig {
        bin: "uteke".into(),
        room: "repo-tole".into(),
        limit: 1,
    };
    let hits = vec![RecallHit {
        score: 0.5,
        content: "x".repeat(MAX_HIT_CHARS + 50),
    }];
    let block = format_recall_block(&cfg, &hits);
    assert!(!block.contains(&"x".repeat(MAX_HIT_CHARS + 50)));
    assert!(block.contains(&"x".repeat(MAX_HIT_CHARS)));
}

/// Fake-binary e2e for recall: the script prints a plausible JSON
/// payload; the parse path must produce hits. Also records argv so
/// the exact CLI contract stays pinned.
#[test]
fn recall_via_fake_binary() {
    let dir = crate::test_dir::TestDir::new("tole-mem");
    let bin = dir.join("uteke");
    let log = dir.join("argv.log");
    crate::test_dir::write_executable(
            &bin,
            format!(
                "#!/bin/sh\necho \"$@\" > {}\necho '[{{\"score\":0.8,\"content\":\"remembered fact\",\"result_type\":\"memory\"}}]'\n",
                log.display()
            ),
        );
    let cfg = MemoryConfig {
        bin: bin.display().to_string(),
        room: "repo-tole".into(),
        limit: 2,
    };
    let hits = recall(&cfg, "state machine").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].content, "remembered fact");
    assert!((hits[0].score - 0.8).abs() < 1e-9);
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(argv.starts_with("room recall"), "{argv}");
    assert!(argv.trim_end().ends_with("-- repo-tole state machine"));
    // #280: a leading-hyphen prompt stays a positional after `--`.
    recall(&cfg, "--namespace evil").unwrap();
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(argv.trim_end().ends_with("-- repo-tole --namespace evil"));
    assert!(argv.contains("--limit 2"));
    assert!(argv.contains("--json"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parses_flat_and_room_shaped_hits() {
    let flat = r#"[{"score":0.5,"content":"flat fact"}]"#;
    let nested = r#"[{"memory":{"id":"m1","content":"room fact"},"score":0.9}]"#;
    assert_eq!(parse_hits(flat).unwrap()[0].content, "flat fact");
    let h = parse_hits(nested).unwrap();
    assert_eq!(h[0].content, "room fact");
    assert!((h[0].score - 0.9).abs() < 1e-9);
    assert!(parse_hits(r#"[{"memory":{"id":"m1"}}]"#).is_err());
}

/// #422: an empty room falls back to the legacy namespace of the same
/// name (memory written before rooms); a failing legacy recall is soft.
#[cfg(unix)]
#[test]
fn empty_room_falls_back_to_the_legacy_namespace() {
    let dir = crate::test_dir::TestDir::new("tole-mem-fb");
    let bin = dir.join("uteke");
    let log = dir.join("argv.log");
    crate::test_dir::write_executable(
            &bin,
            format!(
                "#!/bin/sh\necho \"$@\" >> {}\nif [ \"$1\" = room ]; then echo '[]'; else echo '[{{\"score\":0.4,\"content\":\"legacy fact\"}}]'; fi\n",
                log.display()
            ),
        );
    let cfg = MemoryConfig {
        bin: bin.display().to_string(),
        room: "repo-tole".into(),
        limit: 3,
    };
    let hits = recall(&cfg, "q").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].content, "legacy fact");
    let argv = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = argv.lines().collect();
    assert_eq!(calls.len(), 2, "{argv}");
    assert!(calls[0].starts_with("room recall"), "{argv}");
    assert!(
        calls[1].starts_with("recall --namespace repo-tole"),
        "{argv}"
    );

    // A legacy recall that fails (uteke without namespaces) is soft.
    std::fs::write(
        &bin,
        "#!/bin/sh\nif [ \"$1\" = room ]; then echo '[]'; else exit 2; fi\n",
    )
    .unwrap();
    assert!(recall(&cfg, "q").unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fake-binary e2e for remember: the summary lands as ONE argv
/// element (no shell), typed and tagged for the store.
#[test]
fn remember_via_fake_binary() {
    let dir = crate::test_dir::TestDir::new("tole-mem-w");
    let bin = dir.join("uteke");
    let log = dir.join("argv.log");
    crate::test_dir::write_executable(
        &bin,
        format!(
            "#!/bin/sh\necho \"$@\" > {}\necho \"id: mem-123\"\n",
            log.display()
        ),
    );
    let cfg = MemoryConfig {
        bin: bin.display().to_string(),
        room: "repo-tole".into(),
        limit: 3,
    };
    let out = remember_session(
        &cfg,
        "s-abc",
        "fix the jail",
        "done — tests added",
        false,
        &Default::default(),
    )
    .unwrap();
    assert!(out.contains("id: mem-123"));
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(argv.contains("remember [tole session s-abc] fix the jail → done — tests added"));
    assert!(argv.contains("--room repo-tole"), "{argv}");
    assert!(!argv.contains("--namespace"), "{argv}");
    assert!(argv.contains("--type context"));
    assert!(argv.contains("--tags tole,session"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn write_session_is_typed_decision_with_wrote_tag() {
    let dir = crate::test_dir::TestDir::new("tole-mem-d");
    let bin = dir.join("uteke");
    let log = dir.join("argv.log");
    crate::test_dir::write_executable(
        &bin,
        format!(
            "#!/bin/sh\necho \"$@\" > {}\necho \"id: mem-456\"\n",
            log.display()
        ),
    );
    let cfg = MemoryConfig {
        bin: bin.display().to_string(),
        room: "repo-tole".into(),
        limit: 3,
    };
    remember_session(
        &cfg,
        "s-def",
        "add the jail",
        "done",
        true,
        &Default::default(),
    )
    .unwrap();
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(argv.contains("--type decision"));
    assert!(argv.contains("--tags tole,session,wrote"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remember_newlines_collapsed_to_one_line() {
    let dir = crate::test_dir::TestDir::new("tole-mem-nl");
    let bin = dir.join("uteke");
    let log = dir.join("argv.log");
    crate::test_dir::write_executable(
        &bin,
        format!("#!/bin/sh\necho \"$@\" > {}\necho ok\n", log.display()),
    );
    let cfg = MemoryConfig {
        bin: bin.display().to_string(),
        room: "repo-tole".into(),
        limit: 3,
    };
    remember_session(
        &cfg,
        "s-abc",
        "multi\nline\nprompt",
        "answer",
        false,
        &Default::default(),
    )
    .unwrap();
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(!argv.contains('\n') || argv.lines().count() == 1);
    assert!(argv.contains("multi line prompt"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// #595: the session summary leaves the process (uteke cloud when
/// configured) without any known secret value, even one the 1200-char
/// cap would otherwise cut in half.
#[test]
fn remember_redacts_known_secrets_before_capping() {
    let dir = crate::test_dir::TestDir::new("tole-mem-595");
    let bin = dir.join("uteke");
    let log = dir.join("argv.log");
    crate::test_dir::write_executable(
        &bin,
        format!("#!/bin/sh\necho \"$@\" > {}\necho ok\n", log.display()),
    );
    let cfg = MemoryConfig {
        bin: bin.display().to_string(),
        room: "repo-tole".into(),
        limit: 3,
    };
    let secret = "mem-secret-abcdefgh";
    let secrets = crate::secrets::SecretSet::collect(
        [("TOLE_TEST_MEM_TOKEN".to_string(), secret.to_string())],
        std::iter::empty(),
    );
    // The secret straddles the answer's 1200-char cap.
    // The cap keeps 1200 chars: 1190 + "mem-secret", a prefix the redactor
    // could no longer recognize if it ran after the cap.
    let answer = format!("{}{secret}", "a".repeat(1190));
    remember_session(
        &cfg,
        "s-595",
        &format!("use {secret}"),
        &answer,
        false,
        &secrets,
    )
    .unwrap();
    let argv = std::fs::read_to_string(&log).unwrap();
    assert!(argv.contains("use «TOLE_TEST_MEM_TOKEN»"), "{argv}");
    assert!(!argv.contains("mem-secret"), "{argv}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn hit(c: &str) -> RecallHit {
    RecallHit {
        score: 0.5,
        content: c.into(),
    }
}

fn cfg_x() -> MemoryConfig {
    MemoryConfig {
        bin: "uteke".into(),
        room: "repo-x".into(),
        limit: 3,
    }
}

#[test]
fn block_is_hard_capped_by_items() {
    let hits: Vec<_> = (0..40).map(|i| hit(&format!("fact {i}"))).collect();
    let block = format_recall_block(&cfg_x(), &hits);
    assert!(block.contains("24. (0.50) fact 23"));
    assert!(!block.contains("25. "));
}

#[test]
fn block_is_hard_capped_by_bytes_without_cutting_a_hit() {
    let hits: Vec<_> = (0..10)
        .map(|i| hit(&format!("{i}{}", "y".repeat(100))))
        .collect();
    let block = format_recall_block_bounded(&cfg_x(), &hits, 24, 500);
    assert!(block.len() <= 500, "{}", block.len());
    assert!(block.ends_with("[end recalled memory]"));
    // Every included line is a whole hit.
    for l in block
        .lines()
        .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
    {
        assert!(l.ends_with(&"y".repeat(100)), "{l}");
    }
    // Nothing fits at all → no block, not a bare fence.
    assert_eq!(format_recall_block_bounded(&cfg_x(), &hits, 24, 10), "");
}

#[cfg(unix)]
fn fake_uteke(tag: &str, stdout: &str) -> (MemoryConfig, crate::test_dir::TestDir) {
    let dir = crate::test_dir::TestDir::new(&format!("tole-mem-{tag}"));
    let bin = dir.join("uteke");
    crate::test_dir::write_executable(&bin, format!("#!/bin/sh\ncat <<'EOF'\n{stdout}\nEOF\n"));
    let cfg = MemoryConfig {
        bin: bin.display().to_string(),
        room: "repo-x".into(),
        limit: 99,
    };
    (cfg, dir)
}

#[cfg(unix)]
#[test]
fn recall_dedups_the_batch() {
    let (cfg, _dir) = fake_uteke(
        "dedup",
        r#"[{"content":"Same  fact","score":0.9},{"content":"same fact","score":0.8},{"content":"other","score":0.7}]"#,
    );
    let hits = recall(&cfg, "q").unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].content, "Same  fact");
    assert_eq!(hits[1].content, "other");
}

#[cfg(unix)]
#[test]
fn malformed_batch_fails_whole_not_silently_fewer() {
    // A hit without content invalidates the batch.
    let (cfg, _dir) = fake_uteke("nocontent", r#"[{"content":"ok"},{"score":0.4}]"#);
    let e = recall(&cfg, "q").unwrap_err();
    assert!(e.contains("hit #2"), "{e}");
    // A non-array payload is an error, not an empty success.
    let (cfg, _dir) = fake_uteke("object", r#"{"results":[]}"#);
    assert!(recall(&cfg, "q").unwrap_err().contains("not a JSON array"));
    // A genuinely empty store is still fine.
    let (cfg, _dir) = fake_uteke("empty", "[]");
    assert!(recall(&cfg, "q").unwrap().is_empty());
}
