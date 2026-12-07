//! The new-discussion form: what the owner types and picks, and the request
//! it makes. The serve is the authority on every rule (`tole discuss start`
//! checks them all again); the form refuses what it already knows the serve
//! will refuse, so no call is wasted and the owner is told in plain words.

use super::helpers::HelpersState;
use super::id::is_discussion_id;

/// The serve's limits (`tole_core::discussion`).
pub const MAX_QUESTION_CHARS: usize = 12_000;
pub const MAX_CRITERIA: usize = 12;
pub const MAX_CRITERION_CHARS: usize = 400;
pub const MAX_PARTICIPANTS: usize = 16;
pub const MAX_ROUNDS_CEILING: u32 = 10;

/// The rounds the form offers, and the one it starts on (the serve's own
/// default is 4).
pub const ROUND_CHOICES: [u32; 4] = [2, 3, 4, 6];
pub const DEFAULT_ROUNDS: u32 = 4;
/// The token limits the form offers, and the one it starts on. The serve
/// counts tokens, not money: the estimate says what a limit buys.
pub const BUDGET_CHOICES: [u64; 4] = [30_000, 60_000, 120_000, 250_000];
pub const DEFAULT_BUDGET: u64 = 60_000;

/// Who picks the helpers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HelperMode {
    /// The owner picks them from the helpers listed.
    #[default]
    Owner,
    /// Tole proposes them and the owner confirms before anything runs.
    Tole,
}

/// What a discussion needs, ready for `POST /discussions/estimate` and
/// `POST /discussions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartRequest {
    pub question: String,
    pub criteria: Vec<String>,
    pub participants: Vec<String>,
    pub budget_tokens: u64,
    pub max_rounds: u32,
    /// The id the discussion will have. Absent on an estimate. A start always
    /// names its own, so that pressing it again after an answer that never
    /// came back cannot start a second discussion (the serve refuses an id
    /// that is taken).
    pub id: Option<String>,
}

/// Why the form cannot make a request yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormProblem {
    NoQuestion,
    QuestionTooLong,
    NoCriteria,
    TooManyCriteria,
    CriterionTooLong,
    NoHelpers,
    TooManyHelpers,
    /// A helper that is chosen is not among the helpers listed.
    UnknownHelper,
    /// A helper is named twice (the serve refuses a repeated participant).
    RepeatedHelper,
    /// "Let Tole choose" with no proposal to confirm.
    NoProposal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewForm {
    pub question: String,
    /// One criterion per line.
    pub criteria: String,
    pub mode: HelperMode,
    /// The helpers the owner picked, in the order they were picked.
    pub chosen: Vec<String>,
    /// The helpers Tole proposed, when it did; the owner has not confirmed
    /// them until the request is made.
    pub proposal: Option<Vec<String>>,
    pub rounds: u32,
    pub budget: u64,
}

impl Default for NewForm {
    fn default() -> Self {
        NewForm {
            question: String::new(),
            criteria: String::new(),
            mode: HelperMode::Owner,
            chosen: Vec::new(),
            proposal: None,
            rounds: DEFAULT_ROUNDS,
            budget: DEFAULT_BUDGET,
        }
    }
}

impl NewForm {
    /// How many characters the question has, as the serve counts them.
    pub fn question_chars(&self) -> usize {
        self.question.trim().chars().count()
    }

    /// The criteria the owner wrote: one per non-blank line, trimmed.
    pub fn criteria_list(&self) -> Vec<String> {
        self.criteria
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// The helpers that would take part.
    pub fn participants(&self) -> &[String] {
        match self.mode {
            HelperMode::Owner => &self.chosen,
            HelperMode::Tole => self.proposal.as_deref().unwrap_or(&[]),
        }
    }

    /// Chooses or drops a helper. A name the serve does not accept is never
    /// taken, and no more than the serve allows.
    pub fn toggle_helper(&mut self, name: &str) {
        if let Some(at) = self.chosen.iter().position(|c| c == name) {
            self.chosen.remove(at);
        } else if is_discussion_id(name) && self.chosen.len() < MAX_PARTICIPANTS {
            self.chosen.push(name.to_owned());
        }
    }

    pub fn set_rounds(&mut self, rounds: u32) {
        if ROUND_CHOICES.contains(&rounds) {
            self.rounds = rounds;
        }
    }

    pub fn set_budget(&mut self, budget: u64) {
        if BUDGET_CHOICES.contains(&budget) {
            self.budget = budget;
        }
    }

    /// The request of the form, or why there is none. `helpers` are the ones
    /// the owner can choose: a chosen helper that is not among them was
    /// removed from the configuration since.
    pub fn request(&self, helpers: &HelpersState) -> Result<StartRequest, FormProblem> {
        let question = self.question.trim();
        if question.is_empty() {
            return Err(FormProblem::NoQuestion);
        }
        if question.chars().count() > MAX_QUESTION_CHARS {
            return Err(FormProblem::QuestionTooLong);
        }
        let criteria = self.criteria_list();
        if criteria.is_empty() {
            return Err(FormProblem::NoCriteria);
        }
        if criteria.len() > MAX_CRITERIA {
            return Err(FormProblem::TooManyCriteria);
        }
        if criteria
            .iter()
            .any(|c| c.chars().count() > MAX_CRITERION_CHARS)
        {
            return Err(FormProblem::CriterionTooLong);
        }
        let participants = self.participants();
        if participants.is_empty() {
            return Err(if self.mode == HelperMode::Tole {
                FormProblem::NoProposal
            } else {
                FormProblem::NoHelpers
            });
        }
        if participants.len() > MAX_PARTICIPANTS {
            return Err(FormProblem::TooManyHelpers);
        }
        // The owner's pick and Tole's proposal are held to the same list: a
        // proposal outlives the helpers it was made from.
        if !participants
            .iter()
            .all(|p| helpers.has(p) && is_discussion_id(p))
        {
            return Err(FormProblem::UnknownHelper);
        }
        if participants
            .iter()
            .enumerate()
            .any(|(at, p)| participants[..at].contains(p))
        {
            return Err(FormProblem::RepeatedHelper);
        }
        Ok(StartRequest {
            question: question.to_owned(),
            criteria,
            participants: participants.to_vec(),
            budget_tokens: self.budget,
            max_rounds: self.rounds.clamp(1, MAX_ROUNDS_CEILING),
            id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::helpers::RawProfile;
    use super::*;

    fn helpers(names: &[&str]) -> HelpersState {
        let mut h = HelpersState::default();
        h.loaded(
            names
                .iter()
                .map(|n| RawProfile {
                    name: (*n).into(),
                    ..RawProfile::default()
                })
                .collect(),
        );
        h
    }

    fn form() -> NewForm {
        NewForm {
            question: "  Which tool?  ".into(),
            criteria: "\n It names one \n\n It says why\n".into(),
            chosen: vec!["planner".into(), "skeptic".into()],
            ..NewForm::default()
        }
    }

    #[test]
    fn a_complete_form_makes_a_request_without_an_id() {
        let r = form().request(&helpers(&["planner", "skeptic"])).unwrap();
        assert_eq!(r.question, "Which tool?");
        assert_eq!(r.criteria, ["It names one", "It says why"]);
        assert_eq!(r.participants, ["planner", "skeptic"]);
        assert_eq!((r.budget_tokens, r.max_rounds, r.id), (60_000, 4, None));
    }

    #[test]
    fn each_missing_piece_is_its_own_problem() {
        let h = helpers(&["planner", "skeptic"]);
        let mut f = form();
        f.question = "  \n".into();
        assert_eq!(f.request(&h), Err(FormProblem::NoQuestion));
        let mut f = form();
        f.question = "x".repeat(MAX_QUESTION_CHARS + 1);
        assert_eq!(f.request(&h), Err(FormProblem::QuestionTooLong));
        let mut f = form();
        f.question = "x".repeat(MAX_QUESTION_CHARS);
        assert!(f.request(&h).is_ok(), "exactly the limit is allowed");
        let mut f = form();
        f.criteria = " \n ".into();
        assert_eq!(f.request(&h), Err(FormProblem::NoCriteria));
        f.criteria = "a\n".repeat(MAX_CRITERIA + 1);
        assert_eq!(f.request(&h), Err(FormProblem::TooManyCriteria));
        f.criteria = "x".repeat(MAX_CRITERION_CHARS + 1);
        assert_eq!(f.request(&h), Err(FormProblem::CriterionTooLong));
        let mut f = form();
        f.chosen.clear();
        assert_eq!(f.request(&h), Err(FormProblem::NoHelpers));
        let f = form();
        assert_eq!(
            f.request(&helpers(&["planner"])),
            Err(FormProblem::UnknownHelper),
            "skeptic is no longer a profile"
        );
    }

    #[test]
    fn helpers_toggle_and_a_bad_name_or_a_seventeenth_is_never_taken() {
        let mut f = NewForm::default();
        f.toggle_helper("planner");
        f.toggle_helper("Bad Name");
        f.toggle_helper("planner");
        assert!(f.chosen.is_empty());
        for n in 0..20 {
            f.toggle_helper(&format!("h{n}"));
        }
        assert_eq!(f.chosen.len(), MAX_PARTICIPANTS);
    }

    #[test]
    fn rounds_and_limits_take_only_what_the_form_offers() {
        let mut f = NewForm::default();
        f.set_rounds(99);
        f.set_budget(1);
        assert_eq!((f.rounds, f.budget), (DEFAULT_ROUNDS, DEFAULT_BUDGET));
        f.set_rounds(6);
        f.set_budget(250_000);
        assert_eq!((f.rounds, f.budget), (6, 250_000));
    }

    /// "Let Tole choose" starts nothing without a proposal, and a proposal
    /// is the only thing that fills it: the owner's own picks do not count.
    #[test]
    fn let_tole_choose_needs_a_proposal_to_confirm() {
        let h = helpers(&["planner"]);
        let mut f = form();
        f.mode = HelperMode::Tole;
        assert_eq!(f.request(&h), Err(FormProblem::NoProposal));
        f.proposal = Some(vec!["planner".into()]);
        assert_eq!(f.request(&h).unwrap().participants, ["planner"]);
        f.proposal = Some(vec!["Bad Name".into()]);
        assert_eq!(f.request(&h), Err(FormProblem::UnknownHelper));
    }

    #[test]
    fn a_proposal_is_held_to_the_helpers_and_to_once_each() {
        let h = helpers(&["planner", "skeptic"]);
        let mut f = form();
        f.mode = HelperMode::Tole;
        f.proposal = Some(vec!["planner".into(), "ghost".into()]);
        assert_eq!(
            f.request(&h),
            Err(FormProblem::UnknownHelper),
            "not a profile"
        );
        f.proposal = Some(vec!["planner".into(), "planner".into()]);
        assert_eq!(f.request(&h), Err(FormProblem::RepeatedHelper));
        f.proposal = Some(vec!["planner".into(), "skeptic".into()]);
        assert!(f.request(&h).is_ok());
        f.mode = HelperMode::Owner;
        f.chosen = vec!["skeptic".into(), "skeptic".into()];
        assert_eq!(f.request(&h), Err(FormProblem::RepeatedHelper));
    }
}
