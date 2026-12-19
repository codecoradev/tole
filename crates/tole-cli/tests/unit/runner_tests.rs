use super::*;
use tole_core::register::RegisterWrite;
use tole_core::storage::{Commit, JsonlStorage};

fn storage(tag: &str) -> (JsonlStorage, crate::test_dir::TestDir) {
    let dir = crate::test_dir::TestDir::new(&format!("tole-turn-runner-{tag}"));
    (JsonlStorage::create(&dir, "s", None).unwrap(), dir)
}

#[test]
fn the_session_model_register_wins_over_the_default() {
    let (mut s, dir) = storage("model");
    assert_eq!(session_model(&s, "env-model"), "env-model");
    s.commit(Commit::new().register(RegisterWrite::set(
        "fact",
        "model",
        serde_json::json!("picked"),
    )))
    .unwrap();
    assert_eq!(session_model(&s, "env-model"), "picked");
    s.commit(Commit::new().register(RegisterWrite::set("fact", "model", serde_json::json!("  "))))
        .unwrap();
    assert_eq!(
        session_model(&s, "env-model"),
        "env-model",
        "blank falls back"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn missing_config_message_is_one_clean_line() {
    assert!(
        !MISSING_PROVIDER_CONFIG.contains("  "),
        "{MISSING_PROVIDER_CONFIG}"
    );
    assert!(MISSING_PROVIDER_CONFIG.contains("TOLE_BASE_URL / TOLE_MODEL / TOLE_API_KEY"));
    // The remedy pointer (#1524).
    assert!(MISSING_PROVIDER_CONFIG.contains("tole config check"));
    assert!(MISSING_PROVIDER_CONFIG.contains("tole doctor"));
}
/// A fake `uteke` that prints `body` and logs its argv.
#[cfg(unix)]
fn fake_uteke(tag: &str, body: &str) -> (MemoryConfig, crate::test_dir::TestDir) {
    let dir = crate::test_dir::TestDir::new(&format!("tole-turn-mem-{tag}"));
    let bin = dir.join("uteke");
    crate::test_dir::write_executable(
        &bin,
        format!(
            "#!/bin/sh\necho \"$@\" >> {}/argv.log\n{body}\n",
            dir.display()
        ),
    );
    let cfg = MemoryConfig {
        bin: bin.display().to_string(),
        room: "repo-x".into(),
        limit: 3,
    };
    (cfg, dir)
}

#[cfg(unix)]
#[test]
fn recall_appends_hits_and_degrades_to_the_bare_prompt() {
    assert_eq!(with_recalled_memory(None, "p"), "p");
    let (hit, d1) = fake_uteke("hit", "echo '[{\"score\":0.9,\"content\":\"a fact\"}]'");
    let out = with_recalled_memory(Some(&hit), "p");
    assert!(out.starts_with('p') && out.contains("a fact"), "{out}");
    let (empty, d2) = fake_uteke("empty", "echo '[]'");
    assert_eq!(with_recalled_memory(Some(&empty), "p"), "p");
    let (broken, d3) = fake_uteke("broken", "exit 3");
    assert_eq!(with_recalled_memory(Some(&broken), "p"), "p");
    for d in [d1, d2, d3] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[cfg(unix)]
#[test]
fn remember_stores_the_pre_injection_prompt_in_the_room() {
    remember(None, "s", "p", "a", false); // no memory: a no-op
    let (cfg, dir) = fake_uteke("remember", "echo id");
    remember(Some(&cfg), "s-1", "bare prompt", "the answer", true);
    let argv = std::fs::read_to_string(dir.join("argv.log")).unwrap();
    assert!(
        argv.starts_with("remember [tole session s-1] bare prompt → the answer"),
        "{argv}"
    );
    assert!(
        argv.contains("--room repo-x") && argv.contains("--type decision"),
        "{argv}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn session_effort_register_wins_over_the_default() {
    let dir = crate::test_dir::TestDir::new("tole-effort-reg");
    let mut st = tole_core::storage::JsonlStorage::create(&dir, "e1", None).unwrap();
    assert_eq!(session_effort(&st, Some("low")).as_deref(), Some("low"));
    assert_eq!(session_effort(&st, None), None);
    let set = |st: &mut tole_core::storage::JsonlStorage, v: serde_json::Value| {
        st.commit(tole_core::storage::Commit::new().register(
            tole_core::register::RegisterWrite::set("fact", "reasoning_effort", v),
        ))
        .unwrap();
    };
    set(&mut st, serde_json::json!(" High "));
    assert_eq!(session_effort(&st, Some("low")).as_deref(), Some("high"));
    set(&mut st, serde_json::json!("turbo"));
    assert_eq!(
        session_effort(&st, Some("low")).as_deref(),
        Some("low"),
        "an invalid register value falls back to the default"
    );
    set(&mut st, serde_json::json!(""));
    assert_eq!(session_effort(&st, Some("low")).as_deref(), Some("low"));
    let _ = std::fs::remove_dir_all(dir);
}

// ---- the shared turn runner (#525) ----

use tole_core::mock::MockProvider;
use tole_core::provider::ProviderOutput;

fn final_out(t: &str) -> ProviderOutput {
    ProviderOutput::Final { text: t.into() }
}

fn plan<'a>(
    registry: &'a ToolRegistry,
    cancel: &'a CancelToken,
    resolve_parked: bool,
) -> TurnPlan<'a> {
    TurnPlan {
        cfg: OpenAiConfig::new("http://127.0.0.1:1/v1", "m", "k"),
        registry,
        system_prompt: None,
        cancel,
        observer: None,
        resolve_parked,
        compaction: None,
    }
}

fn text_of(o: &TurnOutcome) -> &str {
    match o {
        TurnOutcome::Final { text, .. } => text,
        other => panic!("expected Final, got {other:?}"),
    }
}

/// Park a turn the way a crash does: the user message is durable and the
/// machine is mid-flight (`Planning`), as in the core's resume tests.
fn park(storage: &mut JsonlStorage) {
    use tole_core::entry::{EntryType, NewEntry};
    use tole_core::state::StateTransition;
    let seq = storage.state().seq;
    storage
        .commit(
            Commit::new()
                .entry(NewEntry::root(
                    EntryType::new(EntryType::MESSAGE),
                    serde_json::json!({"role": "user", "text": "parked prompt"}),
                ))
                .transition(StateTransition::from(seq, Pc::Planning)),
        )
        .unwrap();
    assert_eq!(storage.state().pc, Pc::Planning);
}

#[test]
fn a_plain_turn_runs_the_prompt_and_appends_to_the_log() {
    let (mut s, dir) = storage("plain");
    let reg = ToolRegistry::new();
    let cancel = CancelToken::default();
    let mut p = MockProvider::scripted(vec![final_out("hello")]);
    let out = run_turn_with(&mut s, &mut p, &plan(&reg, &cancel, false), "hi").unwrap();
    assert_eq!(text_of(&out), "hello");
    assert!(
        s.entries().len() >= 2,
        "user message and answer are durable"
    );
    let _ = std::fs::remove_dir_all(dir);
}

fn image(tag: &str) -> tole_core::image::ImageRef {
    tole_core::image::ImageRef {
        path: format!("/ws/{tag}.png"),
        mime: "image/png".into(),
        bytes: 33,
        fnv1a64: format!("{tag:0>16}"),
    }
}

/// #559: an oversize inline image is refused before it is decoded.
#[test]
fn an_oversize_inline_image_is_refused_before_decoding() {
    let cap = tole_core::image::MAX_IMAGE_BYTES as usize;
    let huge = "A".repeat(cap.div_ceil(3) * 4 + 4);
    let e = resolve_inline_image(&huge).unwrap_err();
    assert!(e.contains("cap"), "{e}");
}

/// #559: images ride on ANY turn — the second turn's user message
/// records its own references, and the first keeps only its own.
#[test]
fn each_turn_records_its_own_images() {
    let (mut s, dir) = storage("images");
    let reg = ToolRegistry::new();
    let cancel = CancelToken::default();
    let mut p = MockProvider::scripted(vec![final_out("one"), final_out("two")]);
    run_turn_with(&mut s, &mut p, &plan(&reg, &cancel, false), "first").unwrap();
    let (a, b) = (image("a"), image("b"));
    let out = run_turn_with_images(
        &mut s,
        &mut p,
        &plan(&reg, &cancel, false),
        "second",
        &[a.clone(), b.clone()],
    )
    .unwrap();
    assert_eq!(text_of(&out), "two");
    let users: Vec<_> = s
        .entries()
        .iter()
        .filter(|e| e.payload["role"] == "user")
        .collect();
    assert_eq!(users.len(), 2);
    assert_eq!(users[0].payload["text"], "first");
    assert!(users[0].payload.get("images").is_none());
    assert_eq!(users[1].payload["text"], "second");
    assert_eq!(
        users[1].payload["images"],
        serde_json::json!([a.to_value(), b.to_value()])
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_parked_turn_is_settled_first_only_when_the_plan_asks() {
    let reg = ToolRegistry::new();
    let cancel = CancelToken::default();

    // TUI-style: the parked turn is resolved (consuming one provider
    // output), THEN the new prompt runs (consuming the next).
    let (mut s, dir) = storage("parked-yes");
    park(&mut s);
    let mut p = MockProvider::scripted(vec![final_out("settled"), final_out("answer")]);
    let out = run_turn_with(&mut s, &mut p, &plan(&reg, &cancel, true), "second").unwrap();
    assert_eq!(text_of(&out), "answer");
    assert!(
        s.entries()
            .iter()
            .any(|e| e.payload.to_string().contains("settled")),
        "the parked turn finished before the new prompt"
    );
    let _ = std::fs::remove_dir_all(dir);

    // Server-style (the plan does not ask): the core refuses to start a
    // prompt on a parked session ("resolve the session first"). That is
    // what the server faces always did, and it is why the TUI asks for
    // settling: the refusal surfaces as a storage error, nothing runs.
    let (mut s, dir) = storage("parked-no");
    park(&mut s);
    let before = s.entries().len();
    let mut p = MockProvider::scripted(vec![final_out("answer")]);
    match run_turn_with(&mut s, &mut p, &plan(&reg, &cancel, false), "second") {
        Err(TurnRunError::Storage(e)) => {
            assert!(e.to_string().contains("resolve the session first"), "{e}")
        }
        other => panic!("expected the core's refusal, got {other:?}"),
    }
    assert_eq!(s.entries().len(), before, "nothing was written");
    let _ = std::fs::remove_dir_all(dir);

    // When settling does NOT end Final, that outcome is the answer and
    // the new prompt is not run.
    let (mut s, dir) = storage("parked-stop");
    park(&mut s);
    let mut p = MockProvider::scripted_with_failures(vec![]);
    let out = run_turn_with(&mut s, &mut p, &plan(&reg, &cancel, true), "second").unwrap();
    assert!(matches!(out, TurnOutcome::ProviderFailed { .. }), "{out:?}");
    assert!(
        !s.entries()
            .iter()
            .any(|e| e.payload.to_string().contains("second")),
        "the new prompt was not started"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn compaction_runs_only_when_the_plan_asks() {
    use crate::compaction_host::CompactionSettings;
    let reg = ToolRegistry::new();
    let cancel = CancelToken::default();
    let seeded = |tag: &str| {
        let (mut s, dir) = storage(tag);
        for n in 0..4 {
            let mut p = MockProvider::scripted(vec![final_out(&format!("a{n}"))]);
            run_turn_with(
                &mut s,
                &mut p,
                &plan(&reg, &cancel, false),
                &format!("q{n}"),
            )
            .unwrap();
        }
        // The forced pass of #481: the next prompt compacts first.
        tole_core::compaction::mark_overflow(&mut s).unwrap();
        assert!(tole_core::compaction::overflow_pending(&s));
        (s, dir)
    };

    // The plan asks: the pending pass runs first (consuming the summary
    // output) and then the prompt (consuming the answer).
    let (mut s, dir) = seeded("compact-on");
    let mut on = plan(&reg, &cancel, false);
    on.compaction = Some(CompactionSettings::default());
    let mut p = MockProvider::scripted(vec![final_out("SUMMARY"), final_out("two")]);
    let out = run_turn_with(&mut s, &mut p, &on, "second").unwrap();
    assert_eq!(text_of(&out), "two");
    assert!(!tole_core::compaction::overflow_pending(&s), "the pass ran");
    let _ = std::fs::remove_dir_all(dir);

    // The plan does not ask (the server faces): nothing is compacted and
    // the first output answers the prompt.
    let (mut s, dir) = seeded("compact-off");
    let mut p = MockProvider::scripted(vec![final_out("two")]);
    let out = run_turn_with(&mut s, &mut p, &plan(&reg, &cancel, false), "second").unwrap();
    assert_eq!(text_of(&out), "two");
    assert!(tole_core::compaction::overflow_pending(&s), "no pass ran");
    let _ = std::fs::remove_dir_all(dir);

    // Enabled = false in the settings is off even when the plan asks.
    let (mut s, dir) = seeded("compact-disabled");
    let mut off = plan(&reg, &cancel, false);
    off.compaction = Some(CompactionSettings {
        enabled: false,
        ..CompactionSettings::default()
    });
    let mut p = MockProvider::scripted(vec![final_out("two")]);
    let out = run_turn_with(&mut s, &mut p, &off, "second").unwrap();
    assert_eq!(text_of(&out), "two");
    assert!(tole_core::compaction::overflow_pending(&s));
    let _ = std::fs::remove_dir_all(dir);
}
