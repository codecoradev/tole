//! Words of the Discussions page and the "Get opinions" report (boards S14 and
//! S15). Wording is a draft, as in the rest of [`crate::strings`].
//!
//! Where a word comes from the serve (a question, a digest line, a refusal)
//! the model has already cleaned and cut it; these functions only put the
//! fixed words around it.

mod parts;

pub use parts::*;

use crate::discussions::{
    ActionKind, ActionSlot, Digest, DiscussionRow, FormProblem, Gate, Group, Helper, HelperMode,
    Liveness, Note, Problem, Reason, Report, Standing, StartGate, Summary,
};

pub const TITLE: &str = "Discussions";
pub const SUBTITLE: &str =
    "Ask a few helpers to think about a question from different sides. Tole reports back; you decide.";
pub const NEW: &str = "New";
pub const REFRESH: &str = "Refresh";
pub const REFRESHING: &str = "Refreshing";
pub const FOOTNOTE: &str = "Helpers only read. You decide; they never vote.";

pub const LIST_LABEL: &str = "Discussions";
pub const LIST_READING: &str = "Checking your discussions.";
pub const LIST_FAILED: &str = "Tole could not read your discussions.";
pub const LIST_EMPTY: &str = "No discussions yet. Press New to ask your first question.";
pub const LIST_OUT_OF_DATE: &str =
    "Tole could not read the list just now. What is shown may be out of date.";
pub const LIST_MAY_BE_CUT: &str =
    "Tole's server lists at most 200 discussions, so there may be more than these. The number that needs you is not given.";
pub const NO_QUESTION_SHOWN: &str = "Discussion without a question";
pub const PANE_EMPTY: &str =
    "Pick a discussion to read what the helpers found, or press New to ask a question.";

/// "3 discussions are not shown." for the ones the list has no room for or
/// could not name.
pub fn not_shown(n: usize) -> String {
    match n {
        1 => "1 discussion is not shown.".to_owned(),
        n => format!("{n} discussions are not shown."),
    }
}

pub fn group_title(group: Group) -> &'static str {
    match group {
        Group::NeedsYou => "Needs you",
        Group::Running => "Running",
        Group::Open => "Open",
        Group::Finished => "Finished",
    }
}

fn reason_words(reason: Reason) -> &'static str {
    match reason {
        Reason::PendingApproval => "a request is waiting for your approval",
        Reason::OwnerDecision => "it needs a decision only you can make",
        Reason::Budget => "the token limit was reached",
        Reason::MaxRounds => "the round limit was reached",
        Reason::Stalled => "two rounds in a row added nothing new",
        Reason::Stopped => "it was stopped before it finished",
    }
}

/// The small tag at the right of a row.
pub fn row_tag(row: &DiscussionRow) -> &'static str {
    match row.standing {
        Standing::Open => match row.live {
            Some(Liveness::Running) => "Running",
            Some(Liveness::Interrupted) => "Paused",
            _ => "Open",
        },
        Standing::Closed(Gate::Report) => "Report ready",
        Standing::Closed(Gate::Escalate(_)) => "Stopped",
        Standing::Closed(_) => "Closed",
        Standing::Unreadable => "Not readable",
        Standing::Unknown => "Not known",
    }
}

/// "3 rounds, 12,000 of 60,000 tokens" under the question of a row.
pub fn row_line(row: &DiscussionRow) -> String {
    if let Some(why) = &row.error {
        return format!("Could not be read: {why}");
    }
    let mut parts: Vec<String> = Vec::new();
    match row.standing {
        Standing::Closed(Gate::Escalate(reason)) => {
            let mut why = reason_words(reason).to_owned();
            if let Some(first) = why.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            parts.push(why);
        }
        Standing::Open if row.live == Some(Liveness::Interrupted) => {
            parts.push("Nobody is running it".to_owned());
        }
        _ => {}
    }
    if let Some(n) = row.rounds {
        parts.push(rounds_text(n));
    }
    if let (Some(used), Some(budget)) = (row.tokens_used, row.budget) {
        parts.push(format!("{} of {} tokens", number(used), number(budget)));
    }
    parts.join(" \u{b7} ")
}

/// A number with a comma between thousands.
pub fn number(n: u64) -> String {
    super::panel::thousands(n)
}

/// "1 round", "3 rounds".
fn rounds_text(n: u64) -> String {
    match n {
        1 => "1 round".to_owned(),
        n => format!("{n} rounds"),
    }
}

// ---- the new-discussion form ----

pub const FORM_TITLE: &str = "New discussion";
pub const FORM_SUBTITLE: &str =
    "Ask a few helpers to think about a question from different sides. Tole reports back; you decide.";
pub const QUESTION_LABEL: &str = "Question";
pub const QUESTION_PLACEHOLDER: &str =
    "For example: which invoice tool should we use next year? We send about 40 invoices a month.";
pub const CRITERIA_LABEL: &str = "What a good answer needs";
pub const CRITERIA_HINT: &str = "One line each. The helpers check their answer against this list.";
pub const CRITERIA_PLACEHOLDER: &str = "For example: it names one tool and says why";
pub const WHO_LABEL: &str = "Who takes part";
pub const MODE_OWNER_TITLE: &str = "I choose the helpers";
pub const MODE_OWNER_BODY: &str = "Pick from your helper profiles below.";
pub const MODE_TOLE_TITLE: &str = "Let Tole choose";
pub const MODE_TOLE_BODY: &str =
    "Tole picks helpers for this question. You see its picks and confirm before it starts.";
pub const MODE_TOLE_UNAVAILABLE: &str = "Not available yet: this version cannot pick helpers.";
pub const HELPERS_READING: &str = "Checking your helpers.";
pub const HELPERS_FAILED: &str = "Tole could not read your helpers.";
pub const HELPERS_NONE: &str =
    "No helpers found. Helpers are the profiles in your Tole configuration.";
pub const HELPERS_OUT_OF_DATE: &str = "Tole could not read your helpers just now.";
pub const ROUNDS_LABEL: &str = "Up to rounds";
pub const BUDGET_LABEL: &str = "Token limit";
pub const BUDGET_HINT: &str =
    "A discussion stops at its limits and asks you. Helpers never go over them.";
pub const ESTIMATE_BUTTON: &str = "Check the cost";
pub const ESTIMATE_AGAIN: &str = "Check again";
pub const ESTIMATE_ASKING: &str = "Checking the cost.";
pub const START_BUTTON: &str = "Start discussion";
pub const START_SENDING: &str = "Starting";
pub const START_FIRST_ESTIMATE: &str = "Check the cost before you start.";
pub const START_FOOT: &str =
    "Nothing starts until you press Start. Helpers only read and never change your files.";

pub fn question_count(chars: usize, max: usize) -> String {
    format!(
        "{} of {} characters",
        number(chars as u64),
        number(max as u64)
    )
}

pub fn helper_label(helper: &Helper) -> String {
    match &helper.role {
        Some(role) => format!("{}, {role}", helper.name),
        None => helper.name.clone(),
    }
}

pub fn rounds_label(n: u32) -> String {
    format!("{n} rounds")
}

pub fn budget_label(tokens: u64) -> String {
    format!("{} tokens", number(tokens))
}

pub fn mode_title(mode: HelperMode) -> &'static str {
    match mode {
        HelperMode::Owner => MODE_OWNER_TITLE,
        HelperMode::Tole => MODE_TOLE_TITLE,
    }
}

pub fn mode_body(mode: HelperMode) -> &'static str {
    match mode {
        HelperMode::Owner => MODE_OWNER_BODY,
        HelperMode::Tole => MODE_TOLE_BODY,
    }
}

/// "Tole proposes planner, skeptic. Check them, then press Start."
pub fn proposal_line(names: &[String]) -> String {
    format!(
        "Tole proposes {}. Nothing starts until you press Start.",
        names.join(", ")
    )
}

pub fn form_problem(problem: FormProblem) -> &'static str {
    match problem {
        FormProblem::NoQuestion => "Write your question first.",
        FormProblem::QuestionTooLong => {
            "The question is too long. Shorten it; nothing is cut for you."
        }
        FormProblem::NoCriteria => "Write what a good answer needs, one line each.",
        FormProblem::TooManyCriteria => "That is too many lines. Twelve at most.",
        FormProblem::CriterionTooLong => "One line is too long. 400 characters at most.",
        FormProblem::NoHelpers => "Pick at least one helper.",
        FormProblem::TooManyHelpers => "Too many helpers. Sixteen at most.",
        FormProblem::UnknownHelper => {
            "A helper you picked is no longer in your configuration. Pick again."
        }
        FormProblem::RepeatedHelper => "A helper is named twice. Each helper takes part once.",
        FormProblem::NoProposal => "Tole has not proposed any helpers.",
    }
}

pub fn gate_hint(gate: StartGate) -> &'static str {
    match gate {
        StartGate::Blocked(problem) => form_problem(problem),
        StartGate::NeedsEstimate => START_FIRST_ESTIMATE,
        StartGate::Estimating => ESTIMATE_ASKING,
        StartGate::Ready => START_FOOT,
        StartGate::Sending => "Starting. This takes a moment.",
    }
}

/// The words for a call that did not do what the owner asked. The serve's own
/// text, where it has one, comes already cleaned.
pub fn problem(problem: &Problem) -> String {
    match problem {
        Problem::NotReached => {
            "Tole could not reach its server. It may or may not have arrived.".to_owned()
        }
        Problem::PlanMode => {
            "This server is in plan mode. It starts nothing and changes nothing.".to_owned()
        }
        Problem::NoSuch => "That discussion is no longer there.".to_owned(),
        Problem::Conflict => "Nothing to change: it is closed or already running.".to_owned(),
        Problem::Refused(said) => format!("The server said: {said}"),
        Problem::Failed => "The server could not do that.".to_owned(),
    }
}

/// What the form says about the cost check, the start and the last press.
/// `estimate` and `start` are the failures that belong to the form on screen
/// (the caller drops the others); the reassurance that pressing Start again is
/// safe is given only when `id_kept`, that is, when the next Start names the
/// same discussion as the one that may have arrived.
pub fn form_notes(
    estimate: Option<&Problem>,
    start: Option<&Problem>,
    note: Option<Note>,
    id_kept: bool,
) -> Vec<String> {
    const SAFE: &str = " Pressing Start again is safe: it starts at most once.";
    let mut out = Vec::new();
    if let Some(why) = estimate {
        out.push(format!("Could not check the cost. {}", problem(why)));
    }
    if let Some(why) = start {
        let mut said = format!("The discussion did not start. {}", problem(why));
        if *why == Problem::NotReached && id_kept {
            said.push_str(SAFE);
        }
        out.push(said);
    }
    match note {
        Some(Note::NotSent) => {
            out.push("Nothing was sent: Tole is not connected to its server.".to_owned());
        }
        Some(Note::NoAnswer) => {
            let more = if id_kept { SAFE } else { "" };
            out.push(format!("Tole did not hear back in time.{more}"));
        }
        Some(Note::NoAnswerEstimate) => {
            out.push("Tole did not hear back about the cost check. Check it again.".to_owned());
        }
        // A stop or a resume that was not answered is said beside the report.
        Some(Note::NoAnswerAction) | None => {}
    }
    out
}

// ---- the report ----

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
            Note::NoAnswer | Note::NoAnswerEstimate => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discussions::{ListState, RawRow};

    #[test]
    fn numbers_get_a_comma_between_thousands() {
        assert_eq!(number(0), "0");
        assert_eq!(number(999), "999");
        assert_eq!(number(1_000), "1,000");
        assert_eq!(number(60_000), "60,000");
        assert_eq!(number(1_234_567), "1,234,567");
    }

    fn row(status: &str, rounds: Option<u64>) -> DiscussionRow {
        let mut list = ListState::default();
        list.loaded(vec![RawRow {
            id: "a".into(),
            status: status.into(),
            rounds,
            tokens_used: Some(12_000),
            budget: Some(60_000),
            question: Some("Which?".into()),
            error: None,
        }]);
        list.rows[0].clone()
    }

    #[test]
    fn a_row_says_what_state_it_is_in_and_what_it_used() {
        let done = row("closed (report)", Some(3));
        assert_eq!(row_tag(&done), "Report ready");
        assert_eq!(row_line(&done), "3 rounds \u{b7} 12,000 of 60,000 tokens");
        let stopped = row("closed (escalate: budget)", Some(1));
        assert_eq!(row_tag(&stopped), "Stopped");
        assert!(row_line(&stopped).starts_with("The token limit was reached \u{b7} 1 round"));
        let odd = row("something new", None);
        assert_eq!(row_tag(&odd), "Not known");
        assert_eq!(row_tag(&row("open", None)), "Open", "liveness not read");
    }

    fn report_of(status: &str, state: &str, rounds: usize) -> Report {
        use crate::discussions::{RawDiscussion, RawRound};
        let round = |n: u32| RawRound {
            round: n,
            gate: Some("continue".into()),
            ..RawRound::default()
        };
        Report::new(RawDiscussion {
            id: "a".into(),
            status: status.into(),
            state: state.into(),
            question: "Which?".into(),
            max_rounds: 4,
            rounds: (1..=u32::try_from(rounds).unwrap_or(0))
                .map(round)
                .collect(),
            ..RawDiscussion::default()
        })
        .expect("a report")
    }

    #[test]
    fn one_round_is_a_round() {
        let paused = report_of("open", "interrupted", 1);
        assert!(report_status(&paused).starts_with("Paused after 1 round."));
        let stopped = report_of("closed (escalate: budget)", "closed", 1);
        assert!(report_status(&stopped).starts_with("Stopped after 1 round:"));
        let two = report_of("open", "interrupted", 2);
        assert!(report_status(&two).starts_with("Paused after 2 rounds."));
    }

    #[test]
    fn a_report_is_promised_only_for_a_discussion_that_is_still_open() {
        let open = report_of("open", "running", 1);
        assert_eq!(no_report_line(&open), Some(NO_REPORT_YET));
        let closed = report_of("closed (report)", "closed", 1);
        assert_eq!(no_report_line(&closed), Some(NO_REPORT_CLOSED));
        for status in ["unreadable", "something new"] {
            let said = report_of(status, "closed", 1);
            assert_eq!(no_report_line(&said), None, "{status}");
        }
    }
}
