//! The user message that opens a turn, and the turn it starts.
use super::{drive, settle_final, transcript, TurnObserver, TurnOutcome};
use crate::cancel::CancelToken;
use crate::entry::{EntryType, NewEntry};
use crate::provider::Provider;
use crate::state::{Pc, StateTransition};
use crate::storage::{Commit, Storage, StorageError};
use crate::tool::ToolRegistry;
use serde_json::json;

/// What a user turn starts from.
#[derive(Debug, Clone, Copy)]
pub struct UserTurn<'a> {
    pub text: &'a str,
    /// Recorded as durable references (`payload.images`, never the blob).
    pub images: &'a [crate::image::ImageRef],
    /// The client's id for this submission (#1355), recorded on the user
    /// message (`payload.request_id`) so a retry can be told from a new
    /// prompt, also after a restart. `None` records nothing.
    pub request_id: Option<&'a str>,
}

/// [`super::run_turn_with_images`] for an input that may carry a request id:
/// the user message records the images (#212) and the id (#1355), and the turn
/// is driven to its end. The id is only recorded: the caller decides what a
/// repeat means ([`transcript::submitted`]), before it calls this.
pub fn run_user_turn(
    s: &mut dyn Storage,
    p: &mut dyn Provider,
    registry: &ToolRegistry,
    input: &UserTurn<'_>,
    cancel: &CancelToken,
    observer: Option<&dyn TurnObserver>,
) -> Result<TurnOutcome, StorageError> {
    // Precondition enforced, not just documented: the session must be at a
    // turn boundary — Idle (never started / E1 initial state) or Final
    // (previous turn delivered; B1 chat re-opens it). Anything else means a
    // turn is mid-flight (e.g. after ProviderFailed) and must be resolved
    // via resume/finish first — driving two turns concurrently is a host bug.
    let mut current = s.state().pc;
    // #476: a turn parked after a denied call is settled by the new prompt
    // (the denial note stays in the transcript, so the model still sees it).
    if current == Pc::Planning && transcript::parked_after_denial(s.entries()) {
        settle_final(s)?;
        current = Pc::Final;
    }
    if !matches!(current, Pc::Idle | Pc::Final) {
        return Err(StorageError::Invalid(format!(
            "run_turn requires pc Idle or Final, found {current:?} — resolve the session first (resume/finish)"
        )));
    }
    // (Idle|Final) → Planning, persisting the user message in the same commit.
    // `fact.wrote_this_turn` is deliberately NOT reset here: it is
    // session-scoped (#143) — a session that ever executed a Write is a
    // decision session, including after an abort (post-#84 pc=Final) and
    // across prompt-resumes into fresh run_turn calls.
    let seq = s.state().seq;
    let mut payload = json!({ "role": "user", "text": input.text });
    if !input.images.is_empty() {
        payload["images"] = input.images.iter().map(|i| i.to_value()).collect();
    }
    if let Some(id) = input.request_id {
        payload[transcript::REQUEST_ID] = json!(id);
    }
    s.commit(
        Commit::new()
            .entry(NewEntry::root(EntryType::new(EntryType::MESSAGE), payload))
            .transition(StateTransition::from(seq, Pc::Planning)),
    )?;
    drive(s, p, registry, cancel, observer)
}
