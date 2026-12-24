use super::*;
use serde_json::{json, Value};
use tole_core::entry::{Entry, EntryType, NewEntry};
use tole_core::provider::{ProviderError, ProviderOutput};
use tole_core::storage::{Commit, JsonlStorage, UsageRecord};

struct Fixed(Option<u64>, u32);
impl WindowSource for Fixed {
    fn window(&mut self) -> Option<u64> {
        self.1 += 1;
        self.0
    }
}

struct Summarizer(u32);
impl Provider for Summarizer {
    fn complete(&mut self, _t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        self.0 += 1;
        Ok(ProviderOutput::Final {
            text: "SUMMARY".into(),
        })
    }
    fn last_usage(&self) -> Option<Value> {
        Some(json!({"prompt_tokens": 50_000}))
    }
}

fn session(prompts: &[u64]) -> JsonlStorage {
    let d = crate::test_dir::TestDir::new("tole-compactor");
    let mut s = JsonlStorage::create(&d, "s", None).unwrap();
    for (i, t) in prompts.iter().enumerate() {
        let msg = |role: &str| {
            NewEntry::root(
                EntryType::new(EntryType::MESSAGE),
                json!({"role": role, "text": format!("{role}{i}")}),
            )
        };
        s.commit(Commit::new().entry(msg("user"))).unwrap();
        let out = s.commit(Commit::new().entry(msg("assistant"))).unwrap();
        s.commit(Commit::new().usage(UsageRecord {
            id: String::new(),
            entry_id: out[0].id.clone(),
            usage: json!({"prompt_tokens": t}),
            cost_usd: None,
        }))
        .unwrap();
    }
    s
}

fn compactions(s: &JsonlStorage) -> usize {
    compaction::history(s.entries()).len()
}

#[test]
fn short_sessions_never_look_up_the_window() {
    let mut s = session(&[1_000, 7_999]);
    let mut c = Compactor::new(CompactionSettings::default(), Fixed(Some(8_000), 0), "m1");
    c.before_turn(&mut s, &mut Summarizer(0));
    assert_eq!(c.source.1, 0, "no /models call below the floor");
    assert_eq!(compactions(&s), 0);
}

#[test]
fn a_detected_window_triggers_and_is_looked_up_once() {
    let mut s = session(&[40_000, 110_000]);
    let mut c = Compactor::new(CompactionSettings::default(), Fixed(Some(128_000), 0), "m1");
    let mut p = Summarizer(0);
    c.before_turn(&mut s, &mut p);
    assert_eq!(compactions(&s), 1);
    assert_eq!((c.source.1, p.0), (1, 1));
    // Right after: the summary call does not re-trigger, and the
    // window is not fetched again.
    c.before_turn(&mut s, &mut p);
    assert_eq!((compactions(&s), c.source.1, p.0), (1, 1, 1));
}

#[test]
fn an_explicit_window_wins_and_no_window_means_off() {
    // Explicit 200k on a family model: 110k is below 80% of it, nothing
    // happens, no lookup — the family default (131072, 84%) never leaks.
    let mut s = session(&[40_000, 110_000]);
    let explicit = CompactionSettings {
        window: Some(200_000),
        ..CompactionSettings::default()
    };
    let mut c = Compactor::new(explicit, Fixed(Some(128_000), 0), "glm-4.6");
    c.before_turn(&mut s, &mut Summarizer(0));
    assert_eq!((compactions(&s), c.source.1), (0, 0));
    // No window anywhere: off (looked up once, then remembered).
    let mut c = Compactor::new(CompactionSettings::default(), Fixed(None, 0), "m1");
    c.before_turn(&mut s, &mut Summarizer(0));
    c.before_turn(&mut s, &mut Summarizer(0));
    assert_eq!((compactions(&s), c.source.1), (0, 1));
    // Disabled: nothing at all.
    let off = CompactionSettings {
        enabled: false,
        ..CompactionSettings::default()
    };
    let mut c = Compactor::new(off, Fixed(Some(128_000), 0), "m1");
    c.before_turn(&mut s, &mut Summarizer(0));
    assert_eq!((compactions(&s), c.source.1), (0, 0));
}

/// #481: an overflow flag forces the pass whatever the window says
/// (none known, far below the threshold), once, and is then cleared.
#[test]
fn an_overflow_flag_forces_one_compaction_and_clears() {
    let mut s = session(&[1_000, 2_000]);
    let mut c = Compactor::new(CompactionSettings::default(), Fixed(None, 0), "m1");
    c.before_turn(&mut s, &mut Summarizer(0));
    assert_eq!(compactions(&s), 0, "no flag, no window: nothing");
    compaction::mark_overflow(&mut s).unwrap();
    let mut p = Summarizer(0);
    c.before_turn(&mut s, &mut p);
    assert_eq!((compactions(&s), p.0), (1, 1));
    assert!(!compaction::overflow_pending(&s));
    assert_eq!(c.source.1, 0, "forced: the catalog is not consulted");
    c.before_turn(&mut s, &mut p);
    assert_eq!(compactions(&s), 1, "cleared: not forced again");
}

/// #1480: with the catalog silent, the conservative family default
/// keeps the trigger alive — resolved once, remembered like a probe.
#[test]
fn the_family_default_keeps_compaction_on_when_the_catalog_misses() {
    let mut s = session(&[40_000, 110_000]);
    let mut c = Compactor::new(CompactionSettings::default(), Fixed(None, 0), "glm-4.6");
    let mut p = Summarizer(0);
    c.before_turn(&mut s, &mut p);
    assert_eq!(compactions(&s), 1, "110k is past 80% of the assumed 131072");
    assert_eq!(c.source.1, 1, "the catalog was asked before the default");
    c.before_turn(&mut s, &mut p);
    assert_eq!((compactions(&s), c.source.1), (1, 1), "resolved once");
}

#[test]
fn a_forced_pass_respects_off_and_keeps_the_flag_on_failure() {
    let mut s = session(&[1_000, 2_000]);
    compaction::mark_overflow(&mut s).unwrap();
    let off = CompactionSettings {
        enabled: false,
        ..CompactionSettings::default()
    };
    Compactor::new(off, Fixed(None, 0), "m1").before_turn(&mut s, &mut Summarizer(0));
    assert_eq!(compactions(&s), 0);
    assert!(
        compaction::overflow_pending(&s),
        "--no-compaction: untouched"
    );
    // A failing summary call: the flag stays for the next attempt.
    struct Down;
    impl Provider for Down {
        fn complete(&mut self, _t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
            Err(ProviderError("down".into()))
        }
    }
    let mut c = Compactor::new(CompactionSettings::default(), Fixed(None, 0), "m1");
    c.before_turn(&mut s, &mut Down);
    assert!(compaction::overflow_pending(&s));
    // One settled turn only: nothing to summarize, the flag is dropped.
    let mut one = session(&[1_000]);
    compaction::mark_overflow(&mut one).unwrap();
    c.before_turn(&mut one, &mut Summarizer(0));
    assert_eq!(compactions(&one), 0);
    assert!(!compaction::overflow_pending(&one));
}

#[test]
fn status_reports_each_compaction() {
    let mut s = session(&[40_000, 120_000]);
    let mut c = Compactor::new(CompactionSettings::default(), Fixed(Some(128_000), 0), "m1");
    c.before_turn(&mut s, &mut Summarizer(0));
    let lines = status_lines(s.entries());
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].starts_with("compaction: compaction-1 — 2 earlier entries"),
        "{lines:?}"
    );
    assert!(
        lines[0].contains("120000 prompt tokens before"),
        "{lines:?}"
    );
}
