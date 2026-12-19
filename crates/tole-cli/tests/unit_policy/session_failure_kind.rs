//! The typed cause of a provider failure on the wire problem of a turn (every
//! face that builds its problem from the session log): the kind the log
//! recorded, `unknown` for a log from before the key, and nothing for a stop
//! that is not a provider failure.

use crate::test_dir::TestDir;
use serde_json::json;
use tole_cli::session::problem::wire_in;
use tole_core::cancel::CancelToken;
use tole_core::entry::{Entry, EntryType, NewEntry};
use tole_core::provider::failure::FailureKind as K;
use tole_core::provider::{Provider, ProviderError, ProviderOutput};
use tole_core::storage::{Commit, JsonlStorage, Storage};
use tole_core::tool::ToolRegistry;
use tole_core::turn::{run_turn, TurnOutcome};

/// Fails every call with `text` and reports `kind` for it.
struct Failing(&'static str, Option<K>);

impl Provider for Failing {
    fn complete(&mut self, _: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        Err(ProviderError(self.0.into()))
    }
    fn complete_with_cancel(
        &mut self,
        t: &[Entry],
        _: &CancelToken,
    ) -> Result<ProviderOutput, ProviderError> {
        self.complete(t)
    }
    fn last_failure_kind(&self) -> Option<K> {
        self.1
    }
}

fn failed(tag: &str, text: &'static str, kind: Option<K>) -> (TestDir, JsonlStorage, TurnOutcome) {
    let dir = TestDir::new(tag);
    let mut s = JsonlStorage::create(&dir, tag, None).unwrap();
    let out = run_turn(&mut s, &mut Failing(text, kind), &ToolRegistry::new(), "hi").unwrap();
    (dir, s, out)
}

#[test]
fn a_provider_failure_carries_the_recorded_kind() {
    for k in K::ALL {
        let (_d, s, out) = failed("tole-wk-kind", "refused", Some(k));
        let p = wire_in(&out, &s).expect("a problem");
        assert_eq!(p.failure_kind, Some(k));
        let wire = serde_json::to_value(&p).unwrap();
        assert_eq!(wire["failure_kind"], json!(k.as_str()));
        assert_eq!(wire["kind"], json!("provider"));
    }
}

#[test]
fn prose_that_claims_a_cause_does_not_make_one() {
    let text = "http status: 401 Unauthorized \u{2014} rate limit exceeded, timeout, quota";
    let (_d, s, out) = failed("tole-wk-prose", text, None);
    let wire = serde_json::to_value(wire_in(&out, &s).unwrap()).unwrap();
    assert_eq!(wire["failure_kind"], json!("unknown"));
}

#[test]
fn a_log_from_before_the_key_reads_as_unknown() {
    let dir = TestDir::new("tole-wk-old");
    let mut s = JsonlStorage::create(&dir, "old", None).unwrap();
    let user = NewEntry::root(
        EntryType::new(EntryType::MESSAGE),
        json!({"role": "user", "text": "hi"}),
    );
    let old = json!({"error": "provider failed", "detail": "http status: 429 Too Many Requests"});
    s.commit(Commit::new().entry(user)).unwrap();
    s.commit(Commit::new().entry(NewEntry::root(EntryType::new(EntryType::ERROR), old)))
        .unwrap();
    let out = TurnOutcome::ProviderFailed {
        message: "http status: 429".into(),
    };
    let wire = serde_json::to_value(wire_in(&out, &s).unwrap()).unwrap();
    assert_eq!(wire["failure_kind"], json!("unknown"));
}

#[test]
fn a_stop_that_is_not_a_provider_failure_has_no_kind() {
    let (_d, s, _) = failed("tole-wk-loop", "refused", Some(K::Network));
    let loop_stop = TurnOutcome::LoopDetected {
        tool: "t".into(),
        count: 3,
    };
    let wire = serde_json::to_value(wire_in(&loop_stop, &s).unwrap()).unwrap();
    assert!(wire.get("failure_kind").is_none(), "{wire}");
    assert_eq!(wire["kind"], json!("loop"));
}
