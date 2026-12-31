//! The two `Provider` wrappers of an agent run (`TokenMeter`, and `Tap` for an
//! advisor) hand on every `last_*` read of the provider they wrap. The reads
//! have defaults, so a wrapper that drops one compiles; the cause of a failed
//! run then reads as `unknown` whatever the provider said.

use super::*;
use serde_json::json;
use tole_core::provider::failure::FailureKind;

/// Fails every call and reports something for every `last_*` read.
struct Reporter;

impl Provider for Reporter {
    fn complete(&mut self, _: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        Err(ProviderError("rejected".into()))
    }
    fn last_usage(&self) -> Option<serde_json::Value> {
        Some(json!({"u": 1}))
    }
    fn last_reasoning(&self) -> Option<String> {
        Some("r".into())
    }
    fn last_extra_tool_calls(&self) -> Vec<(String, serde_json::Value)> {
        vec![("t".into(), json!(1))]
    }
    fn last_wire_stats(&self) -> Option<serde_json::Value> {
        Some(json!({"w": 1}))
    }
    fn last_degraded(&self) -> Option<serde_json::Value> {
        Some(json!({"d": 1}))
    }
    fn last_route(&self) -> Option<serde_json::Value> {
        Some(json!({"r": 1}))
    }
    fn last_model(&self) -> Option<serde_json::Value> {
        Some(json!({"m": 1}))
    }
    fn last_failure_kind(&self) -> Option<FailureKind> {
        Some(FailureKind::AuthRefused)
    }
}

fn assert_reads_match(p: &dyn Provider) {
    let r = Reporter;
    assert_eq!(p.last_usage(), r.last_usage());
    assert_eq!(p.last_reasoning(), r.last_reasoning());
    assert_eq!(p.last_extra_tool_calls(), r.last_extra_tool_calls());
    assert_eq!(p.last_wire_stats(), r.last_wire_stats());
    assert_eq!(p.last_degraded(), r.last_degraded());
    assert_eq!(p.last_route(), r.last_route());
    assert_eq!(p.last_model(), r.last_model());
    assert_eq!(p.last_failure_kind(), Some(FailureKind::AuthRefused));
}

#[test]
fn the_token_meter_hands_on_every_read_and_the_failure_kind() {
    let mut meter = TokenMeter {
        inner: Box::new(Reporter),
        budget: Arc::new(tole_core::advisor::Budget::new(1_000_000)),
        tripped: Arc::default(),
        cancel: CancelToken::default(),
    };
    meter.complete(&[]).unwrap_err();
    assert_reads_match(&meter);
}

#[test]
fn the_advisor_tap_hands_on_every_read_and_the_failure_kind() {
    let shared = crate::advisor_host::Shared::new(Arc::new(tole_core::advisor::Budget::new(1_000)));
    let mut tap = crate::advisor_host::Tap::new(Box::new(Reporter), shared, false);
    tap.complete(&[]).unwrap_err();
    assert_reads_match(&tap);
}
