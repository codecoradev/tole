//! The approval rows and bodies serve answers with, redacted (moved out of `approvals.rs`,
//! #1251 size ratchet).

use super::{ApprovalQueue, ApprovalStatus, PendingApproval, EXPIRY_SECS};
use serde_json::{json, Value};

/// `description` redacted with what serve redacts every egress with: the
/// process set (environment names and the role secrets of webhook keys and the
/// serve token) plus the `${NAME}` secrets of `web_fetch` headers, which are
/// only in the set once a session was built.
pub fn redact_description(description: &str) -> String {
    egress_secrets().redact(description).into_owned()
}

pub fn egress_secrets() -> tole_core::secrets::SecretSet {
    let mut set = tole_core::secrets::process_secrets();
    for (name, value) in tole_core::web::header_secrets(&|k| std::env::var(k).ok()) {
        set = set.with(&name, &value);
    }
    set
}

/// JSON view for the REST list.
pub fn approval_json(e: &PendingApproval) -> Value {
    // The description is a tool call's own text (a path, a command, input), so
    // it can carry a secret the model read. `GET /approvals` and the event
    // stream are the one place it left the process unredacted (#911, design
    // section 6, question 11): redact it with the process's secret set.
    let set = egress_secrets();
    let description = set.redact(&e.description).into_owned();
    let mut row = json!({
        "id": e.id,
        "sessionId": e.session_id,
        "tool": e.tool,
        "description": description,
        "status": e.status.as_str(),
        "createdAtMs": e.created_at_ms,
        "expiresInSeconds": EXPIRY_SECS,
    });
    // #1041: the shared, code-derived summary, redacted once more with the
    // egress set (header secrets are only known here). Absent for an entry
    // queued without one, so an old consumer's row is unchanged.
    if let Some(s) = &e.summary {
        row["summary"] = json!(s.finalized(&set));
    }
    if let Some(a) = &e.auto {
        a.add_to_row(&mut row, e.created_at_ms);
    }
    row
}

/// The `POST /sessions/{id}/prompt` body for a turn that stopped on an
/// approval (#571), or `None` when the stop queued nothing. `mark` is
/// [`ApprovalQueue::mark`] taken before the turn: only an entry of this
/// session and `tool` queued DURING the turn counts, so a pre-tool hook
/// denial (the turn reports the same outcome but nothing waits for a
/// decision) is `None`, as is an older undecided entry. The body is
/// `stopReason: "approval_required"` plus the queue row (the
/// `GET /approvals` shape) while that entry is still pending; when it
/// expired or was decided in the meantime `approval` is omitted.
pub fn approval_required_body(
    queue: &ApprovalQueue,
    session_id: &str,
    tool: &str,
    mark: u64,
) -> Option<Value> {
    let e = queue.queued_since(session_id, tool, mark)?;
    let mut out = json!({"stopReason": "approval_required"});
    if e.status == ApprovalStatus::Pending {
        out["approval"] = approval_json(&e);
    }
    Some(out)
}
