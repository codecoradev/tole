//! What the serve answered to the calls the owner made (an estimate, a start,
//! a stop, a resume): the outcome each slot of the view holds, in plain data.
//!
//! The adapter hands each answer over as a [`CallResult`]; the slots decide
//! what it means. A start is the one costly call: it always names its own id
//! (see [`StartRequest::id`]), so an answer that never came back is repaired by
//! asking again, and the serve's "that id has a contract already" is the proof
//! that the first try arrived.

use super::form::StartRequest;
use super::id::DiscussionId;
use crate::plain::{clean_text, printable, printable_text};

/// Longest serve message kept, in characters.
pub const MAX_MESSAGE_CHARS: usize = 300;
/// Longest cost plan kept, in characters.
pub const MAX_PLAN_CHARS: usize = 1_500;
/// Most advice lines kept.
pub const MAX_ADVICE: usize = 6;

/// What a call came to, as the adapter reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallResult<T> {
    Done(T),
    /// The serve answered with a status other than success.
    Refused {
        status: u16,
        message: String,
    },
    /// No answer: not connected, the connection dropped, or the answer could
    /// not be read. The call may or may not have arrived.
    Unreachable,
}

/// Why a call did not do what the owner asked, for the page to word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    NotReached,
    /// The serve runs in plan mode: it starts nothing.
    PlanMode,
    /// There is no such discussion (any more).
    NoSuch,
    /// The discussion is closed, or already running: nothing to change.
    Conflict,
    /// The serve's own rule or message, cleaned (a contract rule, a helper
    /// that is not a profile, a provider that is not set up).
    Refused(String),
    /// Any other status.
    Failed,
    /// A start was answered with success, but not with the discussion it
    /// named: the window does not know what ran. The serve echoes the id its
    /// contract has (`discuss/owner.rs`, `start`), which for a start that
    /// names its id is that id, so an honest serve never says another; a
    /// different one may be running, and a plain retry could spend twice.
    Unclear,
}

impl Problem {
    pub fn from_refusal(status: u16, message: &str) -> Problem {
        let said = printable(message, MAX_MESSAGE_CHARS);
        match status {
            404 => Problem::NoSuch,
            409 if said.contains("plan mode") => Problem::PlanMode,
            409 => Problem::Conflict,
            400 | 503 if !said.is_empty() => Problem::Refused(said),
            _ => Problem::Failed,
        }
    }

    fn of<T>(result: CallResult<T>) -> Result<T, Problem> {
        match result {
            CallResult::Done(v) => Ok(v),
            CallResult::Refused { status, message } => Err(Problem::from_refusal(status, &message)),
            CallResult::Unreachable => Err(Problem::NotReached),
        }
    }
}

/// The answer of `POST /discussions/estimate`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawEstimate {
    pub plan: String,
    pub advice: Vec<String>,
    pub max_calls: u64,
    pub round_floor_tokens: u64,
}

/// A cost estimate for exactly one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Estimate {
    pub request: StartRequest,
    pub plan: String,
    pub advice: Vec<String>,
    pub max_calls: u64,
    pub round_floor_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum EstimateSlot {
    #[default]
    None,
    Asking(StartRequest),
    Ready(Estimate),
    Failed(StartRequest, Problem),
}

impl EstimateSlot {
    pub fn answered(request: StartRequest, result: CallResult<RawEstimate>) -> EstimateSlot {
        match Problem::of(result) {
            Ok(raw) => EstimateSlot::Ready(Estimate {
                plan: printable_text(&clean_text(&raw.plan), MAX_PLAN_CHARS).0,
                advice: raw
                    .advice
                    .iter()
                    .take(MAX_ADVICE)
                    .map(|a| printable(a, MAX_MESSAGE_CHARS))
                    .filter(|a| !a.is_empty())
                    .collect(),
                max_calls: raw.max_calls,
                round_floor_tokens: raw.round_floor_tokens,
                request,
            }),
            Err(problem) => EstimateSlot::Failed(request, problem),
        }
    }

    /// The request this slot is about.
    pub fn request(&self) -> Option<&StartRequest> {
        match self {
            EstimateSlot::None => None,
            EstimateSlot::Asking(r) | EstimateSlot::Failed(r, _) => Some(r),
            EstimateSlot::Ready(e) => Some(&e.request),
        }
    }
}

/// The answer of `POST /discussions`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawStarted {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StartSlot {
    #[default]
    None,
    /// The request (with its id) is on its way.
    Starting(StartRequest),
    Started(DiscussionId),
    Failed(StartRequest, Problem),
}

impl StartSlot {
    /// What the answer to the start of `request` (which names its id) means.
    pub fn answered(request: StartRequest, result: CallResult<RawStarted>) -> StartSlot {
        let named = request.id.as_deref().and_then(DiscussionId::new);
        match result {
            // The start named its own id and the serve echoes the id of the
            // contract it made, so that is the discussion it made. An answer
            // that names another one, or none that can be read, is not
            // believed as a start and is not called a failure either: the
            // serve may have started another discussion (a second spend if
            // the owner pressed again), so the window says it does not know
            // (`Problem::Unclear`) and the page locks Start until the list
            // has been read again or the form has changed.
            CallResult::Done(raw) => match (named, DiscussionId::new(&raw.id)) {
                (Some(n), Some(said)) if said == n => StartSlot::Started(n),
                (Some(_), _) => StartSlot::Failed(request, Problem::Unclear),
                (None, Some(said)) => StartSlot::Started(said),
                (None, None) => StartSlot::Failed(request, Problem::Failed),
            },
            // The id was taken: by the first try of this very start, whose
            // answer never came back. It is running; open it.
            CallResult::Refused {
                status: 409,
                message,
            } if message.contains("already has a contract") && named.is_some() => named.map_or(
                StartSlot::Failed(request, Problem::Conflict),
                StartSlot::Started,
            ),
            other => match Problem::of(other) {
                Err(problem) => StartSlot::Failed(request, problem),
                Ok(_) => StartSlot::Failed(request, Problem::Failed),
            },
        }
    }

    /// The request this slot is about.
    pub fn request(&self) -> Option<&StartRequest> {
        match self {
            StartSlot::Starting(r) | StartSlot::Failed(r, _) => Some(r),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Stop,
    Resume,
}

/// What became of the last stop or resume.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ActionSlot {
    #[default]
    None,
    Working(ActionKind, DiscussionId),
    Done(ActionKind, DiscussionId),
    Failed(ActionKind, DiscussionId, Problem),
}

impl ActionSlot {
    pub fn answered<T>(kind: ActionKind, id: DiscussionId, result: CallResult<T>) -> ActionSlot {
        match Problem::of(result) {
            Ok(_) => ActionSlot::Done(kind, id),
            Err(problem) => ActionSlot::Failed(kind, id, problem),
        }
    }

    pub fn is_working(&self) -> bool {
        matches!(self, ActionSlot::Working(..))
    }

    pub fn id(&self) -> Option<&DiscussionId> {
        match self {
            ActionSlot::None => None,
            ActionSlot::Working(_, id) | ActionSlot::Done(_, id) | ActionSlot::Failed(_, id, _) => {
                Some(id)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn request(id: Option<&str>) -> StartRequest {
        StartRequest {
            question: "q".into(),
            criteria: vec!["c".into()],
            participants: vec!["planner".into()],
            budget_tokens: 60_000,
            max_rounds: 4,
            id: id.map(str::to_owned),
        }
    }

    fn refused<T>(status: u16, message: &str) -> CallResult<T> {
        CallResult::Refused {
            status,
            message: message.into(),
        }
    }

    #[test]
    fn a_refusal_is_worded_by_its_status() {
        assert_eq!(
            Problem::from_refusal(404, "no such discussion"),
            Problem::NoSuch
        );
        assert_eq!(
            Problem::from_refusal(409, "this server runs in plan mode; a discussion spends"),
            Problem::PlanMode
        );
        assert_eq!(Problem::from_refusal(409, "is closed"), Problem::Conflict);
        assert_eq!(
            Problem::from_refusal(400, "the question\u{202E} is empty\n"),
            Problem::Refused("the question is empty".into())
        );
        assert_eq!(Problem::from_refusal(400, ""), Problem::Failed);
        assert_eq!(Problem::from_refusal(500, "boom"), Problem::Failed);
        let Problem::Refused(said) = Problem::from_refusal(503, &"x".repeat(1_000)) else {
            panic!("a 503 with words is said");
        };
        assert!(said.chars().count() <= MAX_MESSAGE_CHARS);
    }

    #[test]
    fn an_estimate_is_for_one_request_and_its_words_are_cleaned() {
        let slot = EstimateSlot::answered(
            request(None),
            CallResult::Done(RawEstimate {
                plan: "line one\nline\u{202E} two\u{1b}[0m".into(),
                advice: vec!["a\u{200B}b".into(); 20],
                max_calls: 20,
                round_floor_tokens: 9_000,
            }),
        );
        let EstimateSlot::Ready(e) = &slot else {
            panic!("ready")
        };
        assert_eq!(e.request, request(None));
        assert!(!e.plan.contains('\u{202E}') && !e.plan.contains('\u{1b}'));
        assert!(e.plan.contains('\n'), "the plan keeps its lines");
        assert_eq!(e.advice.len(), MAX_ADVICE);
        assert_eq!(e.advice[0], "ab");
        assert_eq!(slot.request(), Some(&request(None)));
        let failed = EstimateSlot::answered(request(None), CallResult::<RawEstimate>::Unreachable);
        assert_eq!(
            failed,
            EstimateSlot::Failed(request(None), Problem::NotReached)
        );
    }

    #[test]
    fn a_start_that_arrived_is_started_and_one_that_did_not_says_why() {
        let req = request(Some("d-1-1"));
        let done = StartSlot::answered(
            req.clone(),
            CallResult::Done(RawStarted { id: "d-1-1".into() }),
        );
        assert_eq!(
            done,
            StartSlot::Started(DiscussionId::new("d-1-1").unwrap())
        );
        // The serve echoes the id its contract has, which is the one the
        // start named: an answer that does not say it is not believed as a
        // start, and is not called a plain failure either (what ran is not
        // known, so a second start must not look safe).
        let bad_id = StartSlot::answered(
            req.clone(),
            CallResult::Done(RawStarted { id: "A b".into() }),
        );
        assert_eq!(bad_id, StartSlot::Failed(req.clone(), Problem::Unclear));
        let empty = StartSlot::answered(req.clone(), CallResult::Done(RawStarted::default()));
        assert_eq!(empty, StartSlot::Failed(req.clone(), Problem::Unclear));
        let other = StartSlot::answered(
            req.clone(),
            CallResult::Done(RawStarted { id: "d-2-2".into() }),
        );
        assert_eq!(
            other,
            StartSlot::Failed(req.clone(), Problem::Unclear),
            "another discussion may be running: not known, not a failure"
        );
        let plan = StartSlot::answered(req.clone(), refused(409, "this server runs in plan mode"));
        assert_eq!(plan, StartSlot::Failed(req.clone(), Problem::PlanMode));
        let lost = StartSlot::answered(req.clone(), CallResult::Unreachable);
        assert_eq!(lost, StartSlot::Failed(req, Problem::NotReached));
    }

    /// The repair of a lost answer: the id the start named is taken, which is
    /// proof that the first try arrived. A taken id with no name of ours, or a
    /// 409 about something else, is not that proof.
    #[test]
    fn a_taken_id_is_the_first_try_having_arrived() {
        let req = request(Some("d-1-1"));
        let taken = refused(409, "discussion d-1-1 already has a contract");
        assert_eq!(
            StartSlot::answered(req.clone(), taken),
            StartSlot::Started(DiscussionId::new("d-1-1").unwrap())
        );
        let closed = StartSlot::answered(req.clone(), refused(409, "d-1-1 is closed"));
        assert_eq!(closed, StartSlot::Failed(req, Problem::Conflict));
        let nameless = request(None);
        let taken = refused(409, "discussion x already has a contract");
        assert_eq!(
            StartSlot::answered(nameless.clone(), taken),
            StartSlot::Failed(nameless, Problem::Conflict)
        );
    }

    #[test]
    fn an_action_is_done_or_says_why_not() {
        let id = DiscussionId::new("a").unwrap();
        assert_eq!(
            ActionSlot::answered(ActionKind::Stop, id.clone(), CallResult::Done(())),
            ActionSlot::Done(ActionKind::Stop, id.clone())
        );
        let failed = ActionSlot::answered(
            ActionKind::Resume,
            id.clone(),
            refused::<()>(409, "already running"),
        );
        assert_eq!(
            failed,
            ActionSlot::Failed(ActionKind::Resume, id.clone(), Problem::Conflict)
        );
        assert_eq!(failed.id(), Some(&id));
        assert!(ActionSlot::Working(ActionKind::Stop, id).is_working());
    }
}
