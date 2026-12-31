//! The Discussions page's routes to the model's mirror types, and the model's
//! request back to the client's (#1036).
//!
//! - `GET /discussions` is [`rows`]: at most [`MAX_ROWS`] rows, and how many
//!   more the answer had (the page then says the list is partial);
//! - `GET /discussions/{id}` is [`discussion`]: the rounds' JSON summaries
//!   become the model's [`RawSummary`] (an unknown shape is "no summary", never
//!   a guessed one);
//! - `GET /profiles` is [`profiles`];
//! - the answers of `POST /discussions/estimate`, `POST /discussions`, `.../stop`
//!   and `.../resume` are [`estimate`], [`started`] and [`call_result`];
//! - [`request`] is the model's `StartRequest` as the client's body.
//!
//! Text passes through bounded, never cleaned twice: the model cleans what it
//! draws. Server data never panics: no indexing, no slicing, counters
//! saturate.

mod discussion;
mod text;

#[cfg(test)]
mod tests;

pub use discussion::{discussion, estimate, started};

use tole_client::{DiscussionList, DiscussionRequest, Error, Profiles};
use tole_desktop_model::discussions::{CallResult, RawProfile, RawRow, StartRequest};

use text::{bounded, TEXT_MAX};

/// Most rows handed to the model. The serve lists at most 200 ids (sorted by
/// id, then cut, with no marker): the model treats an answer of 200 rows as
/// possibly cut.
pub const MAX_ROWS: usize = 200;
/// Most profiles handed to the model.
pub const MAX_PROFILES: usize = 200;

/// The rows of an answer, and how many more it had.
pub fn rows(list: &DiscussionList) -> (Vec<RawRow>, usize) {
    let rows = list
        .discussions
        .iter()
        .take(MAX_ROWS)
        .map(|r| RawRow {
            id: bounded(&r.id, TEXT_MAX),
            status: bounded(&r.status, TEXT_MAX),
            rounds: r.rounds,
            tokens_used: r.tokens_used,
            budget: r.budget,
            question: r.question.as_deref().map(|q| bounded(q, TEXT_MAX)),
            error: r.error.as_deref().map(|e| bounded(e, TEXT_MAX)),
        })
        .collect();
    (rows, list.discussions.len().saturating_sub(MAX_ROWS))
}

/// The helpers of `GET /profiles`: the name and the start of the persona.
pub fn profiles(list: &Profiles) -> Vec<RawProfile> {
    list.profiles
        .iter()
        .take(MAX_PROFILES)
        .map(|p| RawProfile {
            name: bounded(&p.name, TEXT_MAX),
            persona: p.persona.as_deref().map(|t| bounded(t, TEXT_MAX)),
            error: p.error.as_deref().map(|e| bounded(e, TEXT_MAX)),
        })
        .collect()
}

/// The model's request as the body the serve takes.
pub fn discussion_request(req: &StartRequest) -> DiscussionRequest {
    DiscussionRequest {
        question: req.question.clone(),
        criteria: req.criteria.clone(),
        participants: req.participants.clone(),
        budget_tokens: req.budget_tokens,
        max_rounds: Some(req.max_rounds),
        files: Vec::new(),
        id: req.id.clone(),
        parallel: false,
    }
}

/// What a call came to: its answer mapped by `map`, the serve's refusal with
/// its status and message, or "no answer" (a failure on the way, a panic, an
/// answer that could not be read). `Unreachable` is the careful word: the call
/// may or may not have arrived.
pub fn call_result<T, U>(
    result: Option<Result<T, Error>>,
    map: impl FnOnce(&T) -> U,
) -> CallResult<U> {
    match result {
        Some(Ok(v)) => CallResult::Done(map(&v)),
        Some(Err(Error::Status {
            status, message, ..
        })) => CallResult::Refused {
            status,
            message: bounded(&message, TEXT_MAX),
        },
        Some(Err(_)) | None => CallResult::Unreachable,
    }
}
