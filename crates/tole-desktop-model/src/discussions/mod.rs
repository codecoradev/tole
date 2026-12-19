//! The Discussions page and the report of a discussion (boards S15 and S14,
//! issue #1036): the model, without a window.
//!
//! What the serve gives, and what the model draws from it (`tole serve`,
//! issue #1042; the desktop reaches it only through `tole-client`):
//!
//! - `GET /discussions` maps to [`RawRow`] (one per discussion; a ledger that
//!   cannot be read is a row with `status` `unreadable`);
//! - `GET /discussions/{id}` maps to [`RawDiscussion`] (the adapter turns the
//!   round summaries, which are JSON, into [`RawSummary`]); it also says
//!   whether anything drives the discussion (`state`);
//! - `GET /profiles` maps to [`RawProfile`]: the helpers an owner can choose;
//! - `POST /discussions/estimate`, `POST /discussions`,
//!   `POST /discussions/{id}/stop` and `POST /discussions/{id}/resume` map to
//!   [`DiscussionsCall`].
//!
//! Not in these routes, so not fed by them: a proposal of helpers by Tole
//! before a discussion exists. The form has the choice ("Let Tole choose",
//! [`HelperMode::Tole`] with `NewForm::proposal`, filled by
//! [`DiscussionsPage::propose`]), but nothing in the serve gives a proposal, so
//! the page says it is not available yet.
//!
//! Not in the model at all: a helper's own words (the serve shows who spoke
//! and the note-taker's digest), "use option B" and "save to memory" (the
//! owner decides outside the discussion), time and money (the serve counts
//! tokens and rounds). A discussion a model starts with the `discuss`
//! tool is an approval, which the Approvals page already shows.
//!
//! [`DiscussionsPage`] is what the window holds; [`DiscussionsView`] is what the
//! driver knows and hands over whole.

mod call;
mod flow;
mod form;
mod held;
mod helpers;
mod id;
mod list;
mod page;
mod page_gate;
mod page_notes;
mod report;
mod report_check;
mod standing;
mod view;

pub use call::{DiscussionsCall, DiscussionsRefused};
pub use flow::{
    ActionKind, ActionSlot, CallResult, Estimate, EstimateSlot, Problem, RawEstimate, RawStarted,
    StartSlot,
};
pub use form::{
    FormProblem, HelperMode, NewForm, StartRequest, BUDGET_CHOICES, DEFAULT_BUDGET, DEFAULT_ROUNDS,
    MAX_CRITERIA, MAX_CRITERION_CHARS, MAX_QUESTION_CHARS, ROUND_CHOICES,
};
pub use helpers::{Helper, HelpersState, RawProfile};
pub use id::{is_discussion_id, DiscussionId};
pub use list::{DiscussionRow, Group, ListState, RawRow, MAX_COUNTED_OPEN};
pub use page::{
    DiscussionStop, DiscussionsPage, ListBody, Note, Pane, ReportBody, StartGate, SEND_TIMEOUT_MS,
};
pub use report::{
    Check, Digest, Disagreement, Outcome, RawCheck, RawDigest, RawDiscussion, RawOutcome, RawRound,
    RawSummary, Report, Round, Summary,
};
pub use standing::{Gate, Liveness, Reason, Standing};
pub use view::{DiscussionsView, ReportSlot};
