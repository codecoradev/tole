//! The tool-call authorization gate (issue #303).
//!
//! One place answers "may this tool call run?" for the turn loop, for both
//! a fresh provider call ([`Mode::Fresh`]) and a crash-replayed intent
//! ([`Mode::Replay`]). The gate is a policy decision point (PDP): it reads
//! the tool's risk ONCE, consults the approver and then the opt-in
//! pre-hooks, and returns either an [`Authorized`] call or a typed
//! [`Denied`]. The caller stays the enforcement point (PEP): durable
//! records, cancel checkpoints, observer and post-hooks live in `turn.rs`.
//!
//! Complete mediation is a compile-time property inside the crate: the
//! only way the turn loop runs a tool is [`Authorized::execute`], and a
//! Write/Destructive [`Authorized`] can only be produced by [`authorize`]
//! (the [`Permit`] constructor is private to this module). The public
//! `Tool` trait and `ToolRegistry::decide` are unchanged.

use crate::approval::Verdict;
use crate::machine::ReplaySafety;
use crate::tool::{Risk, Tool, ToolRegistry};
use serde_json::Value;

/// How the call reached the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A fresh provider tool call: gated whenever risk != ReadOnly.
    Fresh,
    /// A crash-replayed intent. Gated when the recorded safety is
    /// `Guarded` OR the CURRENT registry risk != ReadOnly (#249: the
    /// recorded value may be stale if the host wiring changed).
    Replay { recorded: ReplaySafety },
}

impl Mode {
    fn needs_gate(self, current: Option<Risk>) -> bool {
        let non_read_only = matches!(current, Some(r) if r != Risk::ReadOnly);
        match self {
            Mode::Fresh => non_read_only,
            Mode::Replay { recorded } => recorded == ReplaySafety::Guarded || non_read_only,
        }
    }
}

/// Why the gate refused the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Denied {
    /// The approver denied, or no approver is wired (fails closed).
    Approver,
    /// An opt-in pre-hook exited 2 with this reason.
    #[cfg(feature = "shell-tools")]
    PreHook { reason: String },
    /// The tool is not registered. On replay the caller decides what that
    /// means (see `turn.rs`: the meaning depends on the recorded safety).
    UnknownTool,
}

/// Proof that the approver (and pre-hooks) allowed a non-ReadOnly call.
/// Cannot be constructed outside this module.
#[derive(Debug)]
pub(crate) struct Permit(());

/// An authorized call: the tool, plus a [`Permit`] when it is non-ReadOnly.
/// The risk is carried so callers never re-read it from the tool.
pub(crate) struct Authorized<'a> {
    tool: &'a dyn Tool,
    risk: Risk,
    permit: Option<Permit>,
    /// Where an untrusted tool's run is recorded (#592).
    taint: Option<&'a crate::skill_draft::TaintTracker>,
}

impl Authorized<'_> {
    /// True for Write/Destructive (a [`Permit`] was issued).
    pub(crate) fn is_write(&self) -> bool {
        self.risk != Risk::ReadOnly
    }

    /// The crate-internal execute funnel: consumes the authorization.
    pub(crate) fn execute(self, input: Value) -> Result<Value, String> {
        let Authorized {
            tool,
            risk,
            permit,
            taint,
        } = self;
        debug_assert_eq!(risk != Risk::ReadOnly, permit.is_some());
        // Recorded before the call, so a failed fetch still counts: the
        // request itself reached outside.
        if let Some(t) = taint {
            t.observe_tool(tool.name());
        }
        tool.execute(input)
    }
}

/// Decide whether `name(input)` may run. Order is pinned: lookup, risk
/// (read once), approver, then pre-hook.
pub(crate) fn authorize<'a>(
    registry: &'a ToolRegistry,
    name: &str,
    input: &Value,
    mode: Mode,
) -> Result<Authorized<'a>, Denied> {
    let Some(tool) = registry.get(name) else {
        return Err(Denied::UnknownTool);
    };
    let risk = tool.risk();
    // `needs_gate` can be true for a Guarded replay whose tool is now
    // ReadOnly; the inner check is on the CURRENT risk, so no approver is
    // consulted and no permit issued (quirk pinned by PR 1).
    if mode.needs_gate(Some(risk)) && risk != Risk::ReadOnly {
        if !matches!(registry.decide(name, input), Some(Verdict::Allow)) {
            return Err(Denied::Approver);
        }
        #[cfg(feature = "shell-tools")]
        if let Some(reason) = registry.pre_hook_denial(name, input) {
            return Err(Denied::PreHook { reason });
        }
        return Ok(Authorized {
            tool,
            risk,
            permit: Some(Permit(())),
            taint: registry.taint_tracker(),
        });
    }
    // A non-ReadOnly tool is always gated in both modes, so only ReadOnly
    // reaches here.
    debug_assert_eq!(risk, Risk::ReadOnly);
    Ok(Authorized {
        tool,
        risk,
        permit: None,
        taint: registry.taint_tracker(),
    })
}

#[cfg(test)]
#[path = "../tests/unit/gate_tests.rs"]
mod tests;
