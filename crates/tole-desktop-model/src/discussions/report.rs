//! One discussion read whole (`GET /discussions/{id}`): the question, the
//! rounds with what the note-taker wrote of each, the claim-checker's verdicts
//! and the report. The serve never gives a helper's raw words (a ledger view
//! shows who spoke and the note-taker's digest), so this is what the page can
//! draw; it never invents a helper's opinion.
//!
//! The adapter turns the client's `Discussion` (whose summaries are JSON) into
//! the plain [`RawDiscussion`]; [`Report::new`] cleans and cuts every word.

use super::id::{is_discussion_id, DiscussionId};
use super::standing::{Gate, Liveness, Standing};
use crate::plain::{clean_text, printable, printable_text};

/// Most rounds kept (the serve's ceiling is 10).
pub const MAX_ROUNDS: usize = 10;
/// Most lines kept of one section of a digest, helpers and criteria.
pub const MAX_ITEMS: usize = 24;
/// Longest digest line, criterion or verdict evidence, in characters.
pub const MAX_LINE_CHARS: usize = 600;
/// Longest question and report text kept, in characters.
pub const MAX_TEXT_CHARS: usize = 4_000;

/// What the note-taker made of a round.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RawSummary {
    /// The round has no summary yet.
    #[default]
    None,
    Digest(RawDigest),
    /// Passed on as written: only who spoke is shown.
    Verbatim {
        speakers: Vec<String>,
    },
    /// The note-taker's digest was refused; `reason` says why.
    Fallback {
        speakers: Vec<String>,
        reason: String,
    },
}

/// The sections of a digest. Each line already reads "text (who, where)": the
/// serve joins them, and so do we.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawDigest {
    pub decisions: Vec<String>,
    pub claims: Vec<String>,
    /// (topic, one line per position).
    pub disagreements: Vec<(String, Vec<String>)>,
    pub open_questions: Vec<String>,
    pub actions: Vec<String>,
}

/// The claim-checker's verdict on one acceptance criterion, in the criteria's
/// order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawCheck {
    pub met: bool,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawRound {
    pub round: u32,
    pub speakers: Vec<String>,
    pub summary: RawSummary,
    pub checklist: Vec<RawCheck>,
    pub gate: Option<String>,
    pub tokens: u64,
    pub retries: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawOutcome {
    pub gate: String,
    pub why: String,
    pub text: String,
}

/// `GET /discussions/{id}`, the fields the page uses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawDiscussion {
    pub id: String,
    pub status: String,
    pub question: String,
    pub criteria: Vec<String>,
    pub participants: Vec<String>,
    pub budget: u64,
    pub max_rounds: u32,
    pub tokens_used: u64,
    pub open_calls: u64,
    pub rounds: Vec<RawRound>,
    pub outcome: Option<RawOutcome>,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disagreement {
    pub topic: String,
    pub positions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Digest {
    pub decisions: Vec<String>,
    pub claims: Vec<String>,
    pub disagreements: Vec<Disagreement>,
    pub open_questions: Vec<String>,
    pub actions: Vec<String>,
}

impl Digest {
    pub fn is_empty(&self) -> bool {
        self.decisions.is_empty()
            && self.claims.is_empty()
            && self.disagreements.is_empty()
            && self.open_questions.is_empty()
            && self.actions.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Summary {
    None,
    Digest(Digest),
    Verbatim,
    Fallback { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub met: bool,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    pub number: u32,
    /// The helpers who spoke, names the serve can have given.
    pub speakers: Vec<String>,
    pub summary: Summary,
    pub checks: Vec<Check>,
    pub gate: Option<Gate>,
    pub tokens: u64,
    pub retries: u64,
}

/// How a closed discussion ended: the gate and the report text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub gate: Gate,
    pub why: String,
    /// The report: the serve's words with the line breaks it has.
    pub text: String,
    pub text_cut: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub id: DiscussionId,
    pub standing: Standing,
    pub live: Liveness,
    pub question: String,
    pub criteria: Vec<String>,
    pub helpers: Vec<String>,
    pub budget: u64,
    pub max_rounds: u32,
    pub tokens_used: u64,
    pub open_calls: u64,
    pub rounds: Vec<Round>,
    pub outcome: Option<Outcome>,
}

fn names(raw: &[String]) -> Vec<String> {
    raw.iter()
        .filter(|n| is_discussion_id(n))
        .take(MAX_ITEMS)
        .cloned()
        .collect()
}

fn lines(raw: &[String]) -> Vec<String> {
    raw.iter()
        .take(MAX_ITEMS)
        .map(|l| printable(l, MAX_LINE_CHARS))
        .filter(|l| !l.is_empty())
        .collect()
}

/// One criterion, cleaned. It keeps its place even when nothing readable is
/// left, because the checker's verdicts are paired with the criteria by place.
fn criterion(raw: &str) -> String {
    let said = printable(raw, MAX_LINE_CHARS);
    if said.is_empty() {
        crate::strings::discussions::NO_READABLE_TEXT.to_owned()
    } else {
        said
    }
}

impl Summary {
    fn new(raw: RawSummary) -> Summary {
        match raw {
            RawSummary::None => Summary::None,
            RawSummary::Digest(d) => Summary::Digest(Digest {
                decisions: lines(&d.decisions),
                claims: lines(&d.claims),
                disagreements: d
                    .disagreements
                    .iter()
                    .take(MAX_ITEMS)
                    .map(|(topic, positions)| Disagreement {
                        topic: printable(topic, MAX_LINE_CHARS),
                        positions: lines(positions),
                    })
                    .collect(),
                open_questions: lines(&d.open_questions),
                actions: lines(&d.actions),
            }),
            RawSummary::Verbatim { .. } => Summary::Verbatim,
            RawSummary::Fallback { reason, .. } => Summary::Fallback {
                reason: printable(&reason, MAX_LINE_CHARS),
            },
        }
    }
}

impl Report {
    /// The report of `raw`; `None` for an id the serve cannot have given.
    pub fn new(raw: RawDiscussion) -> Option<Report> {
        let id = DiscussionId::new(&raw.id)?;
        let rounds =
            raw.rounds
                .into_iter()
                .take(MAX_ROUNDS)
                .map(|r| {
                    let speakers = match &r.summary {
                        RawSummary::Verbatim { speakers }
                        | RawSummary::Fallback { speakers, .. } => speakers.clone(),
                        _ => r.speakers.clone(),
                    };
                    Round {
                        number: r.round,
                        speakers: names(&speakers),
                        summary: Summary::new(r.summary),
                        checks: r
                            .checklist
                            .iter()
                            .take(MAX_ITEMS)
                            .map(|c| Check {
                                met: c.met,
                                evidence: printable(&c.evidence, MAX_LINE_CHARS),
                            })
                            .collect(),
                        gate: r.gate.as_deref().map(Gate::parse),
                        tokens: r.tokens,
                        retries: r.retries,
                    }
                })
                .collect();
        let outcome = raw.outcome.map(|o| {
            let (text, text_cut) = printable_text(&clean_text(&o.text), MAX_TEXT_CHARS);
            Outcome {
                gate: Gate::parse(&o.gate),
                why: printable(&o.why, MAX_LINE_CHARS),
                text,
                text_cut,
            }
        });
        Some(Report {
            id,
            standing: Standing::parse(&raw.status),
            live: Liveness::parse(&raw.state),
            question: printable_text(&raw.question, MAX_TEXT_CHARS).0,
            criteria: raw
                .criteria
                .iter()
                .take(MAX_ITEMS)
                .map(|c| criterion(c))
                .collect(),
            helpers: names(&raw.participants),
            budget: raw.budget,
            max_rounds: raw.max_rounds,
            tokens_used: raw.tokens_used,
            open_calls: raw.open_calls,
            rounds,
            outcome,
        })
    }

    /// The number of rounds that finished (have a gate).
    pub fn rounds_done(&self) -> usize {
        self.rounds.iter().filter(|r| r.gate.is_some()).count()
    }

    /// Whether the owner can stop it: it is open and the serve is running it
    /// or nobody is (stopping closes it with the report so far).
    pub fn can_stop(&self) -> bool {
        self.standing.is_open() && matches!(self.live, Liveness::Running | Liveness::Interrupted)
    }

    /// Whether the owner can resume it: open, with nobody driving it.
    pub fn can_resume(&self) -> bool {
        self.standing.is_open() && self.live == Liveness::Interrupted
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    pub fn digest_round(n: u32) -> RawRound {
        RawRound {
            round: n,
            speakers: vec!["planner".into(), "skeptic".into()],
            summary: RawSummary::Digest(RawDigest {
                decisions: vec!["Start with invoices (planner, 3)".into()],
                claims: vec!["3 of 8 reports had unpaid invoices (planner, 2)".into()],
                disagreements: vec![(
                    "Which section first".into(),
                    vec![
                        "Invoices (planner, 3)".into(),
                        "Meetings (skeptic, 4)".into(),
                    ],
                )],
                open_questions: vec!["Who reads it on Monday?".into()],
                actions: vec!["Draft both layouts (planner, 5)".into()],
            }),
            checklist: vec![
                RawCheck {
                    met: true,
                    evidence: "Found in the Reports folder.".into(),
                },
                RawCheck {
                    met: false,
                    evidence: "Nobody showed where this comes from.".into(),
                },
            ],
            gate: Some("continue".into()),
            tokens: 4_000,
            retries: 0,
        }
    }

    pub fn raw(id: &str) -> RawDiscussion {
        RawDiscussion {
            id: id.into(),
            status: "open".into(),
            question: "Which report layout?".into(),
            criteria: vec![
                "It names a layout".into(),
                "It is backed by evidence".into(),
            ],
            participants: vec!["planner".into(), "skeptic".into()],
            budget: 60_000,
            max_rounds: 4,
            tokens_used: 8_000,
            open_calls: 0,
            rounds: vec![digest_round(1), digest_round(2)],
            outcome: None,
            state: "running".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::is_hidden_char;

    #[test]
    fn a_report_keeps_the_rounds_the_helpers_and_the_verdicts() {
        let r = Report::new(raw("which-layout")).unwrap();
        assert_eq!(r.id.as_str(), "which-layout");
        assert_eq!(r.standing, Standing::Open);
        assert_eq!(r.live, Liveness::Running);
        assert_eq!(r.helpers, ["planner", "skeptic"]);
        assert_eq!(r.rounds.len(), 2);
        assert_eq!(r.rounds_done(), 2);
        assert_eq!(r.rounds[0].gate, Some(Gate::Continue));
        assert_eq!(r.rounds[0].checks.len(), 2);
        assert!(!r.rounds[0].checks[1].met);
        assert!(r.can_stop() && !r.can_resume());
        let Summary::Digest(d) = &r.rounds[0].summary else {
            panic!("a digest")
        };
        assert_eq!(d.disagreements[0].positions.len(), 2);
    }

    #[test]
    fn stop_and_resume_follow_whether_anything_drives_it() {
        let mut raw = raw("a");
        raw.state = "interrupted".into();
        let r = Report::new(raw.clone()).unwrap();
        assert!(r.can_stop() && r.can_resume());
        raw.state = "closed".into();
        raw.status = "closed (report)".into();
        let r = Report::new(raw.clone()).unwrap();
        assert!(!r.can_stop() && !r.can_resume());
        raw.status = "open".into();
        raw.state = "mystery".into();
        let r = Report::new(raw).unwrap();
        assert!(!r.can_stop() && !r.can_resume(), "unknown asks nothing");
    }

    #[test]
    fn a_bad_id_is_no_report_and_a_bad_helper_name_is_dropped() {
        assert!(Report::new(raw("A b")).is_none());
        let mut r = raw("ok");
        r.participants = vec!["planner".into(), "Evil\u{202E}".into(), "x y".into()];
        assert_eq!(Report::new(r).unwrap().helpers, ["planner"]);
    }

    /// Every text the serve (and, behind it, a model) wrote is cleaned.
    #[test]
    fn hostile_text_never_reaches_the_report() {
        let hostile = "a\u{202E}b\u{200B}c\u{1b}[31md\ne\u{2028}f\u{0}".to_owned();
        let mut raw = raw("ok");
        raw.question = hostile.clone();
        raw.criteria = vec![hostile.clone()];
        raw.rounds[0].summary = RawSummary::Digest(RawDigest {
            decisions: vec![hostile.clone()],
            claims: vec![hostile.clone()],
            disagreements: vec![(hostile.clone(), vec![hostile.clone()])],
            open_questions: vec![hostile.clone()],
            actions: vec![hostile.clone()],
        });
        raw.rounds[0].checklist[0].evidence = hostile.clone();
        raw.rounds[1].summary = RawSummary::Fallback {
            speakers: vec![hostile.clone()],
            reason: hostile.clone(),
        };
        raw.outcome = Some(RawOutcome {
            gate: "report".into(),
            why: hostile.clone(),
            text: hostile.clone(),
        });
        let r = Report::new(raw).unwrap();
        let mut texts: Vec<&str> = vec![&r.criteria[0], &r.rounds[0].checks[0].evidence];
        texts.push(&r.question);
        let Summary::Digest(d) = &r.rounds[0].summary else {
            panic!()
        };
        texts.extend(
            [
                &d.decisions[0],
                &d.claims[0],
                &d.open_questions[0],
                &d.actions[0],
            ]
            .map(String::as_str),
        );
        texts.extend([
            d.disagreements[0].topic.as_str(),
            &d.disagreements[0].positions[0],
        ]);
        let Summary::Fallback { reason } = &r.rounds[1].summary else {
            panic!()
        };
        texts.push(reason);
        assert!(r.rounds[1].speakers.is_empty(), "a hostile name is dropped");
        let o = r.outcome.as_ref().unwrap();
        texts.push(&o.why);
        for t in &texts {
            // Line breaks of the report and the question are kept as `\n`.
            assert!(!t.chars().any(|c| c != '\n' && is_hidden_char(c)), "{t:?}");
        }
        assert!(!o.text.chars().any(|c| c != '\n' && is_hidden_char(c)));
        assert!(!r.question.contains('\u{202E}') && !o.text.contains('\u{202E}'));
    }

    #[test]
    fn long_text_is_cut_and_the_rounds_are_capped() {
        let mut raw = raw("ok");
        raw.rounds = (1..=30).map(digest_round).collect();
        raw.outcome = Some(RawOutcome {
            gate: "escalate: budget".into(),
            why: "the token budget is spent".into(),
            text: "x".repeat(MAX_TEXT_CHARS * 2),
        });
        let r = Report::new(raw).unwrap();
        assert_eq!(r.rounds.len(), MAX_ROUNDS);
        let o = r.outcome.unwrap();
        assert!(o.text_cut && o.text.chars().count() == MAX_TEXT_CHARS);
    }
}
