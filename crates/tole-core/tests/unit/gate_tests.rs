use super::*;
use crate::approval::{Approver, ToolRequest};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Probe(Risk);
impl Tool for Probe {
    fn name(&self) -> &str {
        "t"
    }
    fn risk(&self) -> Risk {
        self.0
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        Ok(input)
    }
}

struct Fixed(Verdict, Arc<AtomicUsize>);
impl Approver for Fixed {
    fn decide(&self, _r: &ToolRequest<'_>) -> Verdict {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0
    }
    fn interactive(&self) -> bool {
        true
    }
}

struct Named(&'static str);
impl Tool for Named {
    fn name(&self) -> &str {
        self.0
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn execute(&self, _: Value) -> Result<Value, String> {
        Err("offline".into())
    }
}

/// #592: an untrusted tool's run is recorded at the execute funnel,
/// failed or not; a trusted one leaves no mark; no tracker, no record.
#[test]
fn executing_an_untrusted_tool_marks_the_taint_tracker() {
    let tracker = crate::skill_draft::TaintTracker::default();
    let mut r = ToolRegistry::new();
    r.set_taint_tracker(tracker.clone());
    r.register(Box::new(Named("web_fetch"))).unwrap();
    r.register(Box::new(Named("read_file"))).unwrap();
    let run = |name: &str| {
        let a = authorize(&r, name, &json!({}), Mode::Fresh).unwrap();
        let _ = a.execute(json!({}));
    };
    run("read_file");
    assert!(tracker.sources().is_empty());
    run("web_fetch");
    assert_eq!(tracker.sources(), ["web_fetch"]);

    let mut bare = ToolRegistry::new();
    bare.register(Box::new(Named("web_fetch"))).unwrap();
    let a = authorize(&bare, "web_fetch", &json!({}), Mode::Fresh).unwrap();
    let _ = a.execute(json!({}));
    assert_eq!(tracker.sources(), ["web_fetch"]);
}

fn reg(verdict: Verdict, risk: Risk) -> (ToolRegistry, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let mut r = ToolRegistry::with_approver(Fixed(verdict, asked.clone()));
    r.register(Box::new(Probe(risk))).unwrap();
    (r, asked)
}

const MODES: [Mode; 3] = [
    Mode::Fresh,
    Mode::Replay {
        recorded: ReplaySafety::Idempotent,
    },
    Mode::Replay {
        recorded: ReplaySafety::Guarded,
    },
];

#[test]
fn non_read_only_allow_issues_permit_in_every_mode() {
    for risk in [Risk::Write, Risk::Destructive] {
        for mode in MODES {
            let (r, asked) = reg(Verdict::Allow, risk);
            let a = authorize(&r, "t", &json!({}), mode).unwrap();
            assert!(a.permit.is_some() && a.is_write() && a.risk == risk);
            assert_eq!(asked.load(Ordering::SeqCst), 1);
            assert_eq!(a.execute(json!(1)), Ok(json!(1)));
        }
    }
}

#[test]
fn non_read_only_deny_is_approver_denial_in_every_mode() {
    for mode in MODES {
        let (r, _) = reg(Verdict::Deny, Risk::Write);
        assert_eq!(
            authorize(&r, "t", &json!({}), mode).err(),
            Some(Denied::Approver)
        );
    }
}

#[test]
fn read_only_never_asks_the_approver_in_any_mode() {
    // Includes the pinned quirk: Guarded recorded, tool now ReadOnly.
    for mode in MODES {
        let (r, asked) = reg(Verdict::Deny, Risk::ReadOnly);
        let a = authorize(&r, "t", &json!({}), mode).unwrap();
        assert!(a.permit.is_none() && !a.is_write());
        assert_eq!(asked.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn unknown_tool_is_typed_in_every_mode() {
    for mode in MODES {
        let (r, asked) = reg(Verdict::Allow, Risk::Write);
        assert_eq!(
            authorize(&r, "nope", &json!({}), mode).err(),
            Some(Denied::UnknownTool)
        );
        assert_eq!(asked.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn needs_gate_matrix() {
    let g = Mode::Replay {
        recorded: ReplaySafety::Guarded,
    };
    let i = Mode::Replay {
        recorded: ReplaySafety::Idempotent,
    };
    assert!(!Mode::Fresh.needs_gate(Some(Risk::ReadOnly)));
    assert!(Mode::Fresh.needs_gate(Some(Risk::Write)));
    assert!(!Mode::Fresh.needs_gate(None));
    assert!(g.needs_gate(Some(Risk::ReadOnly)));
    assert!(g.needs_gate(None));
    assert!(i.needs_gate(Some(Risk::Write)));
    assert!(!i.needs_gate(Some(Risk::ReadOnly)));
    assert!(!i.needs_gate(None));
}
