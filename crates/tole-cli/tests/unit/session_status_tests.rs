//! Tests of the session status snapshot: window sources, rendering, the
//! cell cache and the #1480 family fallback. Loaded by `status.rs` with
//! `#[path]` so the source file stays under the size cap.

use super::*;
use serde_json::json;
use tole_core::entry::{EntryType, NewEntry};
use tole_core::register::RegisterWrite;
use tole_core::storage::{Commit, JsonlStorage, UsageRecord};

struct Fake(Option<u64>, u32);
impl WindowSource for Fake {
    fn window(&mut self) -> Option<u64> {
        self.1 += 1;
        self.0
    }
}

fn store(tag: &str) -> JsonlStorage {
    let d = crate::test_dir::TestDir::new(&format!("tole-status-{tag}"));
    JsonlStorage::create(&d, "s", None).unwrap()
}

fn turn(s: &mut JsonlStorage, prompt: u64, completion: u64, cached: u64) {
    let msg = |role: &str| {
        NewEntry::root(
            EntryType::new(EntryType::MESSAGE),
            json!({"role": role, "text": role}),
        )
    };
    s.commit(Commit::new().entry(msg("user"))).unwrap();
    let out = s.commit(Commit::new().entry(msg("assistant"))).unwrap();
    s.commit(Commit::new().usage(UsageRecord {
        id: String::new(),
        entry_id: out[0].id.clone(),
        usage: json!({"prompt_tokens": prompt, "completion_tokens": completion,
            "prompt_tokens_details": {"cached_tokens": cached}}),
        cost_usd: None,
    }))
    .unwrap();
}

#[test]
fn fresh_session_is_zeros_and_never_looks_up_a_window() {
    let s = store("fresh");
    let mut src = Fake(Some(128_000), 0);
    let st = session_status(&s, Some("m1"), &CompactionSettings::default(), &mut src);
    assert_eq!(st.model.as_deref(), Some("m1"));
    assert_eq!(st.effort, None);
    assert_eq!(
        (st.last_prompt_tokens, st.input_tokens, st.compactions),
        (0, 0, 0)
    );
    assert_eq!((st.window, src.1), (None, 0));
    assert_eq!(st.context_line(), "context: 0 / unknown");
}

#[test]
fn resumed_session_reports_context_totals_and_detected_window() {
    let mut s = store("resumed");
    turn(&mut s, 30_000, 500, 10_000);
    turn(&mut s, 41_000, 700, 20_000);
    let mut src = Fake(Some(128_000), 0);
    let st = session_status(&s, None, &CompactionSettings::default(), &mut src);
    assert_eq!(st.model, None);
    assert_eq!(st.last_prompt_tokens, 41_000);
    assert_eq!((st.input_tokens, st.output_tokens), (71_000, 1_200));
    assert_eq!(st.cached_tokens, 30_000);
    assert_eq!(st.context_line(), "context: 41k / 128k (32%)");
    assert_eq!(src.1, 1);
}

#[test]
fn explicit_window_wins_and_skips_the_source() {
    let mut s = store("explicit");
    turn(&mut s, 41_000, 1, 0);
    let settings = CompactionSettings {
        window: Some(200_000),
        ..CompactionSettings::default()
    };
    let mut src = Fake(Some(128_000), 0);
    let st = session_status(&s, None, &settings, &mut src);
    assert_eq!((st.window, src.1), (Some(200_000), 0));
    assert_eq!(st.context_line(), "context: 41k / 200k (21%)");
}

#[test]
fn lines_render_dash_for_unset_model_and_effort() {
    let st = session_status(
        &store("lines"),
        None,
        &CompactionSettings::default(),
        &mut Fake(None, 0),
    );
    let l = st.lines();
    assert_eq!(l[0], "model:   -");
    assert_eq!(l[1], "effort:  -");
    assert_eq!(l[2], "context: 0 / unknown");
    assert_eq!(l[3], "tokens:  0 in / 0 out / 0 cached");
    assert_eq!(l[4], "compactions: 0");
}

#[test]
fn unknown_window_is_said_honestly() {
    let mut s = store("unknown");
    turn(&mut s, 41_000, 1, 0);
    let st = session_status(&s, None, &CompactionSettings::default(), &mut Fake(None, 0));
    assert_eq!(st.fraction_used(), None);
    assert_eq!(st.context_line(), "context: 41k / unknown");
}

#[test]
fn pinned_model_and_effort_registers_are_read() {
    let mut s = store("regs");
    s.commit(
        Commit::new()
            .register(RegisterWrite::set("fact", "model", json!("pinned-m")))
            .register(RegisterWrite::set(
                "fact",
                "reasoning_effort",
                json!("high"),
            )),
    )
    .unwrap();
    let st = session_status(
        &s,
        Some("cfg"),
        &CompactionSettings::default(),
        &mut Fake(None, 0),
    );
    assert_eq!(st.model.as_deref(), Some("pinned-m"));
    assert_eq!(st.effort.as_deref(), Some("high"));
}

#[test]
fn snapshot_fields_are_null_when_unknown_and_flag_staleness() {
    let none = StatusSnapshot::json_fields(None, true);
    for k in [
        "model",
        "effort",
        "contextWindow",
        "contextUsed",
        "name",
        "snapshotAt",
    ] {
        assert_eq!(none[k], json!(null), "{k}");
    }
    assert_eq!(none["stale"], json!(true));
    let snap = take_snapshot(&store("snap"), None, &StatusCell::default());
    let f = StatusSnapshot::json_fields(Some(&snap), false);
    assert_eq!(f["model"], json!(null));
    assert_eq!(f["contextWindow"], json!(null), "no window detected");
    assert_eq!(f["windowAssumed"], json!(false), "nothing assumed");
    assert_eq!(f["name"], json!(null));
    assert_eq!(f["stale"], json!(false));
    assert!(f["snapshotAt"].as_u64().unwrap() > 0);
}

#[test]
fn snapshot_uses_the_cached_window_only_for_its_model() {
    let mut s = store("cached");
    turn(&mut s, 41_000, 1, 0);
    s.commit(Commit::new().register(RegisterWrite::set("fact", "model", json!("m1"))))
        .unwrap();
    let mut cell = StatusCell::default();
    cell.set_window("m1", 128_000);
    let f = StatusSnapshot::json_fields(Some(&take_snapshot(&s, None, &cell)), false);
    assert_eq!(
        (f["contextWindow"].clone(), f["contextUsed"].clone()),
        (json!(128_000), json!(41_000))
    );
    s.commit(Commit::new().register(RegisterWrite::set("fact", "model", json!("m2"))))
        .unwrap();
    let f = StatusSnapshot::json_fields(Some(&take_snapshot(&s, None, &cell)), false);
    assert_eq!(
        f["contextWindow"],
        json!(null),
        "another model's window is not reused"
    );
}

/// #1480: a probed catalog window wins and is not assumed; the family
/// default fires only when every source misses and is marked assumed; a
/// model outside the table keeps the disabled path (warning printed once
/// per process, so it is not asserted here).
#[test]
fn window_detection_probes_first_and_assumes_the_family_last() {
    // Probed catalog window: wins, not assumed.
    let cell = std::sync::Mutex::new(StatusCell::default());
    assert!(detect_window_with(
        &cell,
        &mut Fake(Some(262_144), 0),
        "glm-4.6"
    ));
    let c = cell.lock().unwrap();
    assert_eq!(c.window_for("glm-4.6"), Some(262_144));
    assert!(!c.window_assumed_for("glm-4.6"));
    drop(c);

    // Every source misses: the family default stands in, marked assumed.
    assert!(detect_window_with(&cell, &mut Fake(None, 0), "glm-4.7"));
    let c = cell.lock().unwrap();
    assert_eq!(c.window_for("glm-4.7"), Some(131_072));
    assert!(c.window_assumed_for("glm-4.7"));
    drop(c);

    // No family match: still unknown.
    assert!(!detect_window_with(&cell, &mut Fake(None, 0), "m1"));
    let c = cell.lock().unwrap();
    assert_eq!(c.window_for("m1"), None);
}

/// #1480: an assumed window shows in the snapshot and the `tole status`
/// line, visibly marked, while a probed window stays unmarked.
#[test]
fn an_assumed_window_shows_marked_and_a_probed_one_unmarked() {
    let mut s = store("assumed");
    turn(&mut s, 41_000, 1, 0);
    s.commit(Commit::new().register(RegisterWrite::set("fact", "model", json!("glm-4.6"))))
        .unwrap();
    let mut cell = StatusCell::default();
    cell.set_window_assumed("glm-4.6", 131_072);
    let snap = take_snapshot(&s, None, &cell);
    assert!(snap.status.window_assumed);
    assert_eq!(
        snap.status.context_line(),
        "context: 41k / 131k (31%, assumed)"
    );
    let f = StatusSnapshot::json_fields(Some(&snap), false);
    assert_eq!(
        (f["contextWindow"].clone(), f["windowAssumed"].clone()),
        (json!(131_072), json!(true))
    );
    cell.set_window("glm-4.6", 262_144);
    let snap = take_snapshot(&s, None, &cell);
    assert!(!snap.status.window_assumed);
    assert_eq!(snap.status.context_line(), "context: 41k / 262k (16%)");
}
