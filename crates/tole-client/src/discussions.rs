//! The discussion routes (#1042): their types and the client's calls. The
//! stream of one discussion is `Client::follow_discussion`.

use crate::client::Client;
use crate::error::Result;
use crate::route::Route;
use crate::types::wire;
use serde::{Deserialize, Serialize};
use serde_json::Value;

wire! {
/// One row of `GET /discussions`. A ledger that cannot be read is a row
/// with `status` `unreadable` and an `error` instead of the figures.
pub struct DiscussionRow {
    pub id: String,
    /// `open`, `closed (<gate>)` or `unreadable`.
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `GET /discussions`.
pub struct DiscussionList {
    pub discussions: Vec<DiscussionRow>,
}

/// One round of a discussion. `summary` is the scribe's digest (decisions,
/// claims, `disagreements`, open questions, actions) or the list of
/// speakers when it was passed on as written; `checklist` is the
/// claim-checker's verdict per criterion. Both stay as the server's JSON.
pub struct DiscussionRound {
    pub round: u32,
    pub speakers: Vec<String>,
    pub summary: Option<Value>,
    pub checklist: Option<Vec<Value>>,
    pub gate: Option<String>,
    pub tokens: u64,
    pub retries: u64,
    pub charged: Vec<Value>,
}

/// How a closed discussion ended: the gate's decision and the report text.
pub struct DiscussionOutcome {
    pub gate: String,
    pub why: String,
    pub text: String,
}

/// The owner's decision about a helper's first call of an allowed tool
/// (#1039): `verdict` is `allow`, `deny` or `expired`.
pub struct DiscussionToolApproval {
    pub request: String,
    pub tool: String,
    pub verdict: String,
}

/// `GET /discussions/{id}`.
pub struct Discussion {
    pub id: String,
    pub status: String,
    pub question: String,
    pub criteria: Vec<String>,
    pub participants: Vec<String>,
    pub budget: u64,
    pub max_rounds: u32,
    /// The connected tools the owner allowed the helpers (#1039); left
    /// out when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// The owner's decisions about those tools, in ledger order; left out
    /// when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_approvals: Vec<DiscussionToolApproval>,
    pub tokens_used: u64,
    pub open_calls: u64,
    pub rounds: Vec<DiscussionRound>,
    pub outcome: Option<DiscussionOutcome>,
    /// `running` (a thread of this server drives it), `closed`, or
    /// `interrupted` (open and nobody drives it: resume it).
    pub state: String,
    /// The parallel engine (#902); left out when sequential.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parallel: bool,
    /// Web searches (#902); left out when the discussion has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<DiscussionWeb>,
    /// The closed discussion this one continues (#1078); left out when it
    /// continues none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<String>,
    /// The owner's notes, oldest first; left out when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owner_notes: Vec<DiscussionNote>,
}

/// An owner note of a discussion (#1078): the round that was open when it
/// was written, and the start of its text, redacted.
pub struct DiscussionNote {
    pub round: u32,
    pub text: String,
}

/// The answer to `POST /discussions`: the contract is recorded and the
/// discussion runs.
pub struct DiscussionStarted {
    pub id: String,
    pub status: String,
    pub plan: String,
    pub advice: Vec<String>,
}

/// The web searches of a discussion (#902): how many each participant may
/// make, and how many all of them made.
pub struct DiscussionWeb {
    pub per_participant: u32,
    pub used: u32,
}

/// The body of `POST /discussions/{id}/resume`, or no body for a plain
/// resume. `note` is the owner's, at most 12000 characters (#1078).
pub struct DiscussionResume {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The answer to `POST /discussions/{id}/resume`. `continues` is set when
/// the note was for a closed discussion: `id` is then the NEW discussion
/// that continues it.
pub struct DiscussionResumed {
    pub id: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<String>,
}

/// The answer to `POST /discussions/{id}/stop`. `state` is `closed` once
/// the report is written, `running` while its thread is still closing it.
pub struct DiscussionStopped {
    pub id: String,
    pub outcome: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The body of `POST /discussions/estimate`: what the owner types for
/// `tole discuss start`. Participants are profile names of the server
/// owner's user config; `files` are paths inside the server's workspace.
pub struct DiscussionRequest {
    pub question: String,
    pub criteria: Vec<String>,
    pub participants: Vec<String>,
    pub budget_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rounds: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The parallel engine (#902), for a server with the feature
    /// `discussions.parallel`; an older one refuses the field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parallel: bool,
}

/// The answer to the estimate: the cost plan as text and as numbers.
pub struct DiscussionEstimate {
    pub plan: String,
    pub advice: Vec<String>,
    pub participants: Vec<String>,
    pub max_rounds: u32,
    pub max_calls: u64,
    pub budget_tokens: u64,
    pub round_floor_tokens: u64,
    pub files: Vec<String>,
}}

impl Client {
    /// The owner's discussions, as `tole discuss list --json` shows them.
    pub fn discussions(&self) -> Result<DiscussionList> {
        self.call(Route::Discussions, None, "", None)
    }

    /// One discussion: rounds, the gate's report, disagreements, the claim
    /// checks and the tokens used (never a raw contribution).
    pub fn discussion(&self, id: &str) -> Result<Discussion> {
        self.call(Route::Discussion, Some(id), "", None)
    }

    /// The dry run of `tole discuss start`: validates the request and says
    /// what it may cost. Writes nothing and calls no model.
    pub fn estimate_discussion(&self, req: &DiscussionRequest) -> Result<DiscussionEstimate> {
        self.call(Route::DiscussionEstimate, None, "", Some(req))
    }

    /// `tole discuss start` as the owner: records the contract and returns at
    /// once; the discussion runs on the server. Follow it with
    /// [`Client::discussion`].
    pub fn start_discussion(&self, req: &DiscussionRequest) -> Result<DiscussionStarted> {
        self.call(Route::StartDiscussion, None, "", Some(req))
    }

    /// `tole discuss resume`: continue one that was interrupted.
    pub fn resume_discussion(&self, id: &str) -> Result<DiscussionResumed> {
        self.call(Route::ResumeDiscussion, Some(id), "", None)
    }

    /// `tole discuss resume --note` (#1078): continue an interrupted
    /// discussion with an owner note, or a closed one as a new discussion
    /// ([`DiscussionResumed::continues`]). A server without the feature
    /// `discussions.note` ([`crate::Info`]) does not read the note, so ask
    /// first.
    pub fn continue_discussion(&self, id: &str, note: &str) -> Result<DiscussionResumed> {
        let note = Some(note.to_string());
        let body = DiscussionResume { note };
        self.call(Route::ResumeDiscussion, Some(id), "", Some(&body))
    }

    /// Stop a discussion: it closes with the ledger's escalation.
    pub fn stop_discussion(&self, id: &str) -> Result<DiscussionStopped> {
        self.call(Route::StopDiscussion, Some(id), "", None)
    }
}
