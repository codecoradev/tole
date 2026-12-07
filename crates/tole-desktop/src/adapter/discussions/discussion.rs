//! `GET /discussions/{id}` and the answers of the start and the estimate.

use serde_json::Value;
use tole_client::{Discussion, DiscussionEstimate, DiscussionRound, DiscussionStarted};
use tole_desktop_model::discussions::{
    RawCheck, RawDigest, RawDiscussion, RawEstimate, RawOutcome, RawRound, RawStarted, RawSummary,
};

use super::text::{bounded, REPORT_MAX, TEXT_MAX};

/// Most rounds, lines of a digest section and helpers handed over.
const MAX_ROUNDS: usize = 12;
const MAX_LINES: usize = 32;

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .take(MAX_LINES)
                .map(|s| bounded(s, TEXT_MAX))
                .collect()
        })
        .unwrap_or_default()
}

fn text(v: Option<&Value>) -> String {
    v.and_then(Value::as_str)
        .map(|s| bounded(s, TEXT_MAX))
        .unwrap_or_default()
}

/// The scribe's digest as the serve's JSON shows it. A shape this version does
/// not know is no summary.
fn summary(v: Option<&Value>) -> RawSummary {
    let Some(v) = v.filter(|v| v.is_object()) else {
        return RawSummary::None;
    };
    match v.get("kind").and_then(Value::as_str) {
        Some("digest") => RawSummary::Digest(RawDigest {
            decisions: strings(v.get("decisions")),
            claims: strings(v.get("claims")),
            disagreements: v
                .get("disagreements")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .take(MAX_LINES)
                        .map(|d| (text(d.get("topic")), strings(d.get("positions"))))
                        .collect()
                })
                .unwrap_or_default(),
            open_questions: strings(v.get("open_questions")),
            actions: strings(v.get("actions")),
        }),
        Some("verbatim") => RawSummary::Verbatim {
            speakers: strings(v.get("speakers")),
        },
        Some("fallback") => RawSummary::Fallback {
            speakers: strings(v.get("speakers")),
            reason: text(v.get("reason")),
        },
        _ => RawSummary::None,
    }
}

fn round(r: &DiscussionRound) -> RawRound {
    RawRound {
        round: r.round,
        speakers: r
            .speakers
            .iter()
            .take(MAX_LINES)
            .map(|s| bounded(s, TEXT_MAX))
            .collect(),
        summary: summary(r.summary.as_ref()),
        checklist: r
            .checklist
            .iter()
            .flatten()
            .take(MAX_LINES)
            .map(|c| RawCheck {
                met: c.get("met").and_then(Value::as_bool).unwrap_or(false),
                evidence: text(c.get("evidence")),
            })
            .collect(),
        gate: r.gate.as_deref().map(|g| bounded(g, TEXT_MAX)),
        tokens: r.tokens,
        retries: r.retries,
    }
}

/// The discussion as the model's mirror: at most [`MAX_ROUNDS`] rounds.
pub fn discussion(d: &Discussion) -> RawDiscussion {
    RawDiscussion {
        id: bounded(&d.id, TEXT_MAX),
        status: bounded(&d.status, TEXT_MAX),
        question: bounded(&d.question, TEXT_MAX),
        criteria: d
            .criteria
            .iter()
            .take(MAX_LINES)
            .map(|c| bounded(c, TEXT_MAX))
            .collect(),
        participants: d
            .participants
            .iter()
            .take(MAX_LINES)
            .map(|p| bounded(p, TEXT_MAX))
            .collect(),
        budget: d.budget,
        max_rounds: d.max_rounds,
        tokens_used: d.tokens_used,
        open_calls: d.open_calls,
        rounds: d.rounds.iter().take(MAX_ROUNDS).map(round).collect(),
        outcome: d.outcome.as_ref().map(|o| RawOutcome {
            gate: bounded(&o.gate, TEXT_MAX),
            why: bounded(&o.why, TEXT_MAX),
            text: bounded(&o.text, REPORT_MAX),
        }),
        state: bounded(&d.state, TEXT_MAX),
    }
}

pub fn estimate(e: &DiscussionEstimate) -> RawEstimate {
    RawEstimate {
        plan: bounded(&e.plan, REPORT_MAX),
        advice: e
            .advice
            .iter()
            .take(MAX_LINES)
            .map(|a| bounded(a, TEXT_MAX))
            .collect(),
        max_calls: e.max_calls,
        round_floor_tokens: e.round_floor_tokens,
    }
}

pub fn started(s: &DiscussionStarted) -> RawStarted {
    RawStarted {
        id: bounded(&s.id, TEXT_MAX),
    }
}
