//! A failed turn, from what the serve says of it: the typed cause.
//!
//! The serve names the cause of a failed provider call as `failure_kind`, from
//! the HTTP status and the transport's error class (never from the service's
//! text), in two places: the `problem` of the prompt answer, and the durable
//! `provider failed` error entry (history and the live stream). Both are read
//! here into the model's [`Failure`], which has the owner's words and keeps the
//! serve's own text, cleaned and cut, for "Show technical details" only.
//!
//! Decisions, all on the careful side:
//!
//! - Only a problem of kind `provider` is a failure of the AI service; any other
//!   kind (a loop, a stop gate, an approval, storage) says nothing here.
//! - A provider failure with no kind (an older serve, a log from before the key),
//!   a name this window does not know, or a value that is not a string is
//!   `Unknown`, whose words say that nothing is known. Never an error.
//! - The kind is taken by name through [`FailureKind::from_wire`], so the client's
//!   enum and the model's cannot disagree silently (a test covers every name).
//! - The text is the serve's `detail`; the model cleans and bounds it.
//!
//! This adds no event: the model's turn state does not change, and the driver
//! decides when the window shows the failure.

use serde_json::Value;
use tole_client::{Entry, Error, Problem, PromptReply};
use tole_desktop_model::task::{Failure, FailureKind};

/// The `error` field of the entry core writes when a turn ends on a provider failure.
const PROVIDER_FAILED: &str = "provider failed";

/// The failure a `problem` of a prompt answer stands for; `None` unless it is a
/// failure of the provider.
pub fn problem_failure(problem: &Problem) -> Option<Failure> {
    if problem.kind != "provider" {
        return None;
    }
    let kind = problem
        .failure_kind
        .map_or(FailureKind::Unknown, |k| FailureKind::from_wire(k.as_str()));
    Some(Failure::new(kind, problem.detail.as_deref()))
}

/// The failure of a prompt call's return: the `problem` of its answer. `None`
/// for a failed call (no answer to read) and for an answer without a provider
/// problem.
pub fn prompt_failure(result: &Result<PromptReply, Error>) -> Option<Failure> {
    problem_failure(result.as_ref().ok()?.problem.as_ref()?)
}

/// The failure a durable entry records; `None` for any other entry.
pub fn entry_failure(e: &Entry) -> Option<Failure> {
    let p = &e.payload;
    if e.kind.as_str() != "error" || p.get("error").and_then(Value::as_str) != Some(PROVIDER_FAILED)
    {
        return None;
    }
    let kind = p
        .get("failure_kind")
        .and_then(Value::as_str)
        .map_or(FailureKind::Unknown, FailureKind::from_wire);
    Some(Failure::new(kind, p.get("detail").and_then(Value::as_str)))
}
