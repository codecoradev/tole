//! The words of the report pane of the Discussions page (board S15): the
//! states, the round lines, the checks and the limits, and the note of the
//! last stop or resume. Split from the parent module to keep it under the
//! size cap; re-exported there, so callers say `strings::discussions::x`.

use super::{number, problem, reason_words, rounds_text};
use crate::discussions::{
    ActionKind, ActionSlot, Digest, Gate, Liveness, Note, Report, Standing, Summary,
};

pub const REPORT_READING: &str = "Reading this discussion.";
pub const REPORT_FAILED: &str = "Tole could not read this discussion.";
pub const REPORT_OUT_OF_DATE: &str =
    "Tole could not read it just now. What is shown may be out of date.";
pub const STOP_BUTTON: &str = "Stop here";
pub const RESUME_BUTTON: &str = "Resume";
pub const FOUND_TITLE: &str = "What the helpers found";
pub const FOUND_NOTE: &str = "Written by the note-taker. You decide; this is not a vote.";
pub const NO_REPORT_YET: &str = "There is no report yet. It is written when the discussion ends.";
pub const NO_REPORT_CLOSED: &str = "This discussion closed, and no report was found for it.";
/// The name of the whole report region (the question, the findings, the list,
/// the rounds and the limits).
pub const REPORT_LABEL: &str = "Report of this discussion";

/// What is said where the findings would be when there are none: a report is
/// promised only for a discussion that is still open; for one that closed it
/// is said that none was found, and for one whose state is not known nothing
/// is promised or denied.
pub fn no_report_line(report: &Report) -> Option<&'static str> {
    match report.standing {
        Standing::Open => Some(NO_REPORT_YET),
        Standing::Closed(_) => Some(NO_REPORT_CLOSED),
        Standing::Unreadable | Standing::Unknown => None,
    }
}
pub const CHECKED_TITLE: &str = "Your list, checked";
pub const HELPERS_TITLE: &str = "Helpers";
pub const LIMITS_TITLE: &str = "Limits you set";
pub const QUESTION_TITLE: &str = "Question";
pub const ALWAYS_PRESENT: &str =
    "Also always present: a note-taker who writes each round's summary, and a fact-checker.";
pub const LIMITS_NOTE: &str =
    "When a limit is reached, the helpers stop and Tole asks you. They never go over.";
pub const REPORT_CUT: &str = "The report is long. This is the start of it.";
pub const ROUND_NO_SUMMARY: &str = "No summary yet.";

pub fn report_status(report: &Report) -> String {
    let done = report.rounds_done();
    let of = format!("{done} of up to {} rounds", report.max_rounds);
    match report.standing {
        Standing::Open => match report.live {
            Liveness::Running => format!("Running. {of}."),
            Liveness::Interrupted => format!(
                "Paused after {}. Nobody is running it. You can resume it or stop it.",
                rounds_text(u64::try_from(done).unwrap_or(u64::MAX))
            ),
            _ => "Not finished. Tole could not tell whether it is running.".to_owned(),
        },
        Standing::Closed(Gate::Report) => {
            format!("Done. The helpers' answer meets your list. {of}.")
        }
        Standing::Closed(Gate::Escalate(reason)) => format!(
            "Stopped after {}: {}. Tole is reporting to you.",
            rounds_text(u64::try_from(done).unwrap_or(u64::MAX)),
            reason_words(reason)
        ),
        Standing::Closed(_) => format!("Closed. {of}."),
        Standing::Unreadable => "Tole could not read this discussion.".to_owned(),
        Standing::Unknown => "State not known.".to_owned(),
    }
}

pub fn round_title(n: u32) -> String {
    format!("Round {n}")
}

/// The gate's word after a round.
pub fn round_gate(gate: Gate) -> &'static str {
    match gate {
        Gate::Report => "Criteria met",
        Gate::Continue => "Goes on",
        Gate::Escalate(_) => "Stopped here",
        Gate::Unknown => "",
    }
}

/// The one line of a round that is shut: what the note-taker made of it.
pub fn round_summary_line(summary: &Summary, speakers: &[String]) -> String {
    match summary {
        Summary::None => ROUND_NO_SUMMARY.to_owned(),
        Summary::Digest(d) => digest_line(d),
        Summary::Verbatim => format!(
            "Short round, passed on as written. Spoke: {}.",
            names(speakers)
        ),
        Summary::Fallback { reason } => format!(
            "The note-taker's summary was not usable ({reason}). Spoke: {}.",
            names(speakers)
        ),
    }
}

fn names(speakers: &[String]) -> String {
    if speakers.is_empty() {
        "nobody named".to_owned()
    } else {
        speakers.join(", ")
    }
}

fn digest_line(d: &Digest) -> String {
    if d.is_empty() {
        return "The helpers added nothing new.".to_owned();
    }
    let mut parts = Vec::new();
    let mut count = |n: usize, one: &str, many: &str| match n {
        0 => {}
        1 => parts.push(format!("1 {one}")),
        n => parts.push(format!("{n} {many}")),
    };
    count(d.decisions.len(), "decision", "decisions");
    count(d.claims.len(), "claim", "claims");
    count(d.disagreements.len(), "disagreement", "disagreements");
    count(d.open_questions.len(), "open question", "open questions");
    count(d.actions.len(), "next step", "next steps");
    parts.join(", ")
}

pub const SECTION_DECISIONS: &str = "Decisions";
pub const SECTION_CLAIMS: &str = "Claims";
pub const SECTION_DISAGREEMENTS: &str = "Disagreements";
pub const SECTION_OPEN: &str = "Open questions";
pub const SECTION_ACTIONS: &str = "Next steps";

pub fn check_tag(met: bool) -> &'static str {
    if met {
        "Met"
    } else {
        "Not met"
    }
}

pub fn limits_rounds(report: &Report) -> String {
    format!(
        "Rounds {} of up to {}",
        report.rounds_done(),
        report.max_rounds
    )
}

pub fn limits_tokens(report: &Report) -> String {
    format!(
        "Tokens {} of {}",
        number(report.tokens_used),
        number(report.budget)
    )
}

/// What the last stop or resume came to, for the discussion that is open.
pub fn action_note(action: &ActionSlot, shown: &str, note: Option<Note>) -> Option<String> {
    let for_this = |id: &crate::discussions::DiscussionId| id.as_str() == shown;
    match action {
        ActionSlot::Working(kind, id) if for_this(id) => Some(match kind {
            ActionKind::Stop => "Stopping.".to_owned(),
            ActionKind::Resume => "Resuming.".to_owned(),
        }),
        ActionSlot::Done(kind, id) if for_this(id) => Some(match kind {
            ActionKind::Stop => "Stopped. Tole is closing it with a report.".to_owned(),
            ActionKind::Resume => "Running again.".to_owned(),
        }),
        ActionSlot::Failed(kind, id, why) if for_this(id) => Some(format!(
            "{} {}",
            match kind {
                ActionKind::Stop => "It could not be stopped.",
                ActionKind::Resume => "It could not be resumed.",
            },
            problem(why)
        )),
        _ => match note? {
            Note::NotSent => {
                Some("Nothing was sent: Tole is not connected to its server.".to_owned())
            }
            Note::NoAnswerAction => Some("Tole did not hear back in time.".to_owned()),
            // About the form, never beside a report (`report_note`).
            Note::NoAnswer | Note::NoAnswerEstimate | Note::LateStart => None,
        },
    }
}
