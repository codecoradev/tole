//! More words of the Discussions page: the tone and the spoken name of a row,
//! the cost check, and the parts of a round. Split from the parent module to
//! keep it small; re-exported there, so callers say `strings::discussions::x`.

use super::{number, row_line, row_tag};
use crate::discussions::{Digest, DiscussionRow, Estimate, Gate, Liveness, Round, Standing};
use crate::tokens::Tone;

/// Stands in a report for a criterion of which nothing readable is left.
pub const NO_READABLE_TEXT: &str = "(no readable text)";
pub const ESTIMATE_TITLE: &str = "What it will cost";
pub const ESTIMATE_STALE: &str = "The form changed. Check the cost again before you start.";
pub const ROUNDS_TITLE: &str = "Rounds";
pub const NO_ROUNDS: &str = "No round has finished yet.";
pub const CRITERIA_TITLE: &str = "What a good answer needs";

/// "3 helpers are not shown." for the ones the list has no room for or could
/// not name.
pub fn helpers_not_shown(n: usize) -> String {
    match n {
        1 => "1 helper is not shown.".to_owned(),
        n => format!("{n} helpers are not shown."),
    }
}

/// The colour meaning of the tag of a row: green for a report that is ready or
/// a discussion that runs, amber for one that needs the owner, grey otherwise,
/// red for one that cannot be read.
pub fn row_tone(row: &DiscussionRow) -> Tone {
    match row.standing {
        Standing::Open => match row.live {
            Some(Liveness::Running) => Tone::Good,
            Some(Liveness::Interrupted) => Tone::Attention,
            _ => Tone::Neutral,
        },
        Standing::Closed(Gate::Report) => Tone::Good,
        Standing::Closed(Gate::Escalate(_)) => Tone::Attention,
        Standing::Closed(_) | Standing::Unknown => Tone::Neutral,
        Standing::Unreadable => Tone::Bad,
    }
}

/// What a reader hears for a row: the question, the tag and the line under it.
pub fn row_label(row: &DiscussionRow) -> String {
    let mut parts = vec![
        row.question
            .clone()
            .unwrap_or_else(|| super::NO_QUESTION_SHOWN.to_owned()),
        row_tag(row).to_owned(),
    ];
    let line = row_line(row);
    if !line.is_empty() {
        parts.push(line);
    }
    parts.join(", ")
}

/// "At most 24 model calls. At least 3,000 tokens for each round."
pub fn estimate_limits(estimate: &Estimate) -> String {
    let calls = match estimate.max_calls {
        1 => "At most 1 model call.".to_owned(),
        n => format!("At most {} model calls.", number(n)),
    };
    format!(
        "{calls} At least {} tokens for each round.",
        number(estimate.round_floor_tokens)
    )
}

/// What a round cost: "12,000 tokens", and the retries when there were some.
pub fn round_meta(round: &Round) -> String {
    let mut out = format!("{} tokens", number(round.tokens));
    match round.retries {
        0 => {}
        1 => out.push_str(" \u{b7} 1 retry"),
        n => out.push_str(&format!(" \u{b7} {n} retries")),
    }
    out
}

/// The non-empty parts of a digest, each with its title and its lines.
pub fn digest_sections(digest: &Digest) -> Vec<(&'static str, Vec<String>)> {
    let disagreements = digest
        .disagreements
        .iter()
        .map(|d| {
            if d.positions.is_empty() {
                d.topic.clone()
            } else {
                format!("{}: {}", d.topic, d.positions.join(" / "))
            }
        })
        .collect();
    [
        (super::SECTION_DECISIONS, digest.decisions.clone()),
        (super::SECTION_CLAIMS, digest.claims.clone()),
        (super::SECTION_DISAGREEMENTS, disagreements),
        (super::SECTION_OPEN, digest.open_questions.clone()),
        (super::SECTION_ACTIONS, digest.actions.clone()),
    ]
    .into_iter()
    .filter(|(_, lines): &(_, Vec<String>)| !lines.is_empty())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discussions::{Disagreement, ListState, RawRow};

    fn row(status: &str, question: Option<&str>) -> DiscussionRow {
        let mut list = ListState::default();
        list.loaded(vec![RawRow {
            id: "a".into(),
            status: status.into(),
            rounds: Some(2),
            tokens_used: Some(1_000),
            budget: Some(60_000),
            question: question.map(str::to_owned),
            error: None,
        }]);
        list.rows[0].clone()
    }

    #[test]
    fn a_row_has_a_tone_and_a_spoken_name_with_a_question_even_when_there_is_none() {
        assert_eq!(row_tone(&row("closed (report)", None)), Tone::Good);
        assert_eq!(
            row_tone(&row("closed (escalate: budget)", None)),
            Tone::Attention
        );
        assert_eq!(row_tone(&row("unreadable", None)), Tone::Bad);
        assert_eq!(row_tone(&row("open", None)), Tone::Neutral);
        let named = row_label(&row("closed (report)", Some("Which tool?")));
        assert_eq!(
            named,
            "Which tool?, Report ready, 2 rounds \u{b7} 1,000 of 60,000 tokens"
        );
        assert!(row_label(&row("open", None)).starts_with("Discussion without a question, Open"));
    }

    #[test]
    fn helpers_left_out_are_counted() {
        assert_eq!(helpers_not_shown(1), "1 helper is not shown.");
        assert_eq!(helpers_not_shown(3), "3 helpers are not shown.");
    }

    #[test]
    fn a_digest_names_only_its_parts_that_have_lines() {
        let digest = Digest {
            decisions: vec!["Use A".into()],
            disagreements: vec![
                Disagreement {
                    topic: "Cost".into(),
                    positions: vec!["cheap".into(), "dear".into()],
                },
                Disagreement {
                    topic: "Bare".into(),
                    positions: vec![],
                },
            ],
            ..Digest::default()
        };
        let sections = digest_sections(&digest);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0], ("Decisions", vec!["Use A".to_owned()]));
        assert_eq!(
            sections[1].1,
            vec!["Cost: cheap / dear".to_owned(), "Bare".to_owned()]
        );
        assert!(digest_sections(&Digest::default()).is_empty());
    }

    #[test]
    fn a_round_says_its_tokens_and_a_cost_check_says_its_floor() {
        let round = Round {
            number: 1,
            speakers: vec![],
            summary: crate::discussions::Summary::None,
            checks: vec![],
            gate: None,
            tokens: 12_000,
            retries: 2,
        };
        assert_eq!(round_meta(&round), "12,000 tokens \u{b7} 2 retries");
        let estimate = Estimate {
            request: crate::discussions::StartRequest {
                question: "q".into(),
                criteria: vec![],
                participants: vec![],
                budget_tokens: 1,
                max_rounds: 1,
                id: None,
            },
            plan: String::new(),
            advice: vec![],
            max_calls: 1,
            round_floor_tokens: 3_000,
        };
        assert_eq!(
            estimate_limits(&estimate),
            "At most 1 model call. At least 3,000 tokens for each round."
        );
    }
}
