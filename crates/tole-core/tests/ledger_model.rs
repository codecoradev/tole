//! #1521: every answered provider call leaves in the ledger which model (and
//! provider) answered it, and a ledger with or without that record replays.

use serde_json::{json, Value};
use tole_core::entry::Entry;
use tole_core::provider::{Provider, ProviderError, ProviderOutput};
use tole_core::secrets::SecretSet;
use tole_core::storage::{JsonlStorage, Storage};
use tole_core::tool::ToolRegistry;
use tole_core::transcript::{answered_by, provider_steps, MODEL_KEY};
use tole_core::turn::run_turn;

#[path = "support/test_dir.rs"]
mod test_dir;
use test_dir::TestDir;

/// Answers every call with text; reports `usage` and `who`.
struct Named {
    usage: Option<Value>,
    who: Option<Value>,
}

impl Provider for Named {
    fn complete(&mut self, _: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        Ok(ProviderOutput::Final { text: "ok".into() })
    }
    fn last_usage(&self) -> Option<Value> {
        self.usage.clone()
    }
    fn last_model(&self) -> Option<Value> {
        self.who.clone()
    }
}

fn who(model: &str) -> Option<Value> {
    Some(json!({"model": model, "provider": "api.example"}))
}

fn session(tag: &str) -> (TestDir, JsonlStorage) {
    let dir = TestDir::new(&format!("tole-ledger-model-{tag}"));
    let s = JsonlStorage::create(&dir, "s", None).unwrap();
    (dir, s)
}

#[test]
fn each_call_records_the_model_it_ran_on_and_it_survives_a_reopen_and_a_compact() {
    let (dir, mut s) = session("turn");
    let reg = ToolRegistry::new();
    for model in ["first", "second"] {
        let mut p = Named {
            usage: Some(json!({"prompt_tokens": 3})),
            who: who(model),
        };
        run_turn(&mut s, &mut p, &reg, "hi").unwrap();
    }
    let want = [
        json!({"prompt_tokens": 3, "tole_model": {"model": "first", "provider": "api.example"}}),
        json!({"prompt_tokens": 3, "tole_model": {"model": "second", "provider": "api.example"}}),
    ];
    let rows =
        |s: &JsonlStorage| -> Vec<Value> { s.usages().iter().map(|u| u.usage.clone()).collect() };
    assert_eq!(rows(&s), want);
    s.compact().unwrap();
    drop(s);
    let s = JsonlStorage::open(dir.join("s.jsonl")).unwrap();
    assert_eq!(rows(&s), want);
}

#[test]
fn a_call_without_usage_is_still_attributed_and_is_not_a_provider_step() {
    let (_dir, mut s) = session("no-usage");
    let mut p = Named {
        usage: None,
        who: who("m"),
    };
    run_turn(&mut s, &mut p, &ToolRegistry::new(), "hi").unwrap();
    assert_eq!(s.usages().len(), 1);
    assert_eq!(s.usages()[0].usage[MODEL_KEY]["model"], "m");
    assert_eq!(provider_steps(s.usages()), 0, "no usage was reported");
}

#[test]
fn a_provider_that_does_not_say_leaves_the_row_as_it_was() {
    let (_dir, mut s) = session("silent");
    let mut p = Named {
        usage: Some(json!({"prompt_tokens": 3})),
        who: None,
    };
    run_turn(&mut s, &mut p, &ToolRegistry::new(), "hi").unwrap();
    assert_eq!(s.usages()[0].usage, json!({"prompt_tokens": 3}));
}

#[test]
fn only_known_names_are_recorded_redacted_visible_and_capped() {
    let secrets = SecretSet::default().with("MY_TOKEN", "ledger-secret-0123456789");
    let of = |who: Value| {
        let p = Named {
            usage: None,
            who: Some(who),
        };
        answered_by(&p, &secrets)
    };
    assert_eq!(
        of(json!({"model": " m ", "provider": "", "api_key": "k", "url": "https://u:p@h"})),
        Some(json!({"model": "m"})),
        "a blank name and every other key are left out"
    );
    for unknown in [json!({}), json!("m"), json!({"model": 7, "provider": null})] {
        assert_eq!(of(unknown.clone()), None, "{unknown}");
    }
    // The secret sits across the cap: redacted first, so no part of it stays.
    let long = format!("{}ledger-secret-0123456789", "x".repeat(110));
    let out = of(json!({"model": long, "provider": "a\u{1b}[2J\u{202e}b\n"})).unwrap();
    let model = out["model"].as_str().unwrap();
    assert!(!model.contains("ledger-secret"), "{model}");
    assert_eq!(model.chars().count(), 120);
    assert_eq!(out["provider"], "a\\u{1b}[2J\\u{202e}b");
}

#[test]
fn the_summary_call_of_a_compaction_records_its_own_model() {
    let (_dir, mut s) = session("compaction");
    let named = |model: &str| Named {
        usage: Some(json!({"prompt_tokens": 3})),
        who: who(model),
    };
    for prompt in ["one", "two"] {
        run_turn(&mut s, &mut named("chat"), &ToolRegistry::new(), prompt).unwrap();
    }
    let done = tole_core::compaction::compact(&mut s, &mut named("summary"), 1)
        .unwrap()
        .expect("a settled turn to summarize");
    let row = s.usages().last().unwrap();
    assert_eq!(row.entry_id, done.entry_id);
    assert_eq!(row.usage[MODEL_KEY]["model"], "summary");
}

/// The wire line of the row is the one every earlier build reads: the same
/// record fields, with the new key inside the free-form `usage` object.
#[test]
fn the_record_shape_on_disk_is_unchanged() {
    let (dir, mut s) = session("wire");
    let mut p = Named {
        usage: Some(json!({"prompt_tokens": 3})),
        who: who("m"),
    };
    run_turn(&mut s, &mut p, &ToolRegistry::new(), "hi").unwrap();
    let log = std::fs::read_to_string(dir.join("s.jsonl")).unwrap();
    let row = log
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["kind"] == "usage")
        .expect("a usage line");
    let keys: Vec<&String> = row.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["entryId", "id", "kind", "seq", "usage"]);
}
