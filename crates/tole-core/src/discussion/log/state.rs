//! The state of a discussion, folded from its ledger, and what must happen
//! next. Everything here is computed from the records; nothing is written.

use super::{Event, Next, Reservation};
use crate::discussion::{
    is_small, Continues, Contract, Contribution, CriterionVerdict, Gate, GateInput, OwnerNote,
    RoundSummary, ToolApproval, ToolVerdict, MAX_OWNER_NOTES,
};
use std::collections::{BTreeMap, BTreeSet};

/// The folded log.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub contract: Option<Contract>,
    rosters: BTreeMap<u32, Vec<String>>,
    pub contributions: Vec<Contribution>,
    pub summaries: BTreeMap<u32, RoundSummary>,
    pub verdicts: BTreeMap<u32, Vec<CriterionVerdict>>,
    /// Settled spend, plus every unsettled reservation at its estimate.
    pub tokens_used: u64,
    pub reservations: BTreeMap<String, Reservation>,
    /// The line a call that may have had a reply was settled at.
    replies: BTreeMap<String, u64>,
    flags: BTreeMap<u32, (bool, bool)>,
    pub gates: BTreeMap<u32, Gate>,
    pub closed: Option<(Gate, String)>,
    /// The owner's decisions about allowed tools, in ledger order (#1039).
    pub tool_approvals: Vec<ToolApproval>,
    /// What the owner added after the contract, oldest first (#1078).
    pub notes: Vec<OwnerNote>,
    /// The closed discussion this one continues, if it does (#1078).
    pub continues: Option<Continues>,
    pub last_seq: u64, // seq of the last ledger line: where a follower resumes
}

/// The ledger line a call or entry id (`c12`, `e12`) names.
fn line_of(id: &str) -> Option<u64> {
    id.get(1..).and_then(|n| n.parse().ok())
}

impl State {
    pub(super) fn fold(events: impl IntoIterator<Item = Event>) -> Self {
        let mut s = State::default();
        for e in events {
            s.apply(e);
        }
        s
    }

    pub(super) fn apply(&mut self, e: Event) {
        self.last_seq += 1;
        match e {
            Event::Contract(c) => self.contract = Some(c),
            Event::Continuation {
                contract,
                continues,
                notes,
            } => {
                self.contract = Some(contract);
                self.continues = Some(continues);
                self.notes = notes
                    .into_iter()
                    .map(|text| OwnerNote {
                        seq: self.last_seq,
                        round: 1,
                        text,
                    })
                    .collect();
            }
            Event::OwnerNote { round, text } => self.notes.push(OwnerNote {
                seq: self.last_seq,
                round,
                text,
            }),
            Event::Roster {
                round,
                participants,
            } => {
                self.rosters.insert(round, participants);
            }
            Event::Contribution(c) => {
                // By round, then contract order: a parallel round writes its
                // turns as they arrive (#1585).
                let who = self.contract.as_ref().map(|k| &k.participants);
                let place = |c: &Contribution| {
                    (
                        c.round,
                        who.and_then(|w| w.iter().position(|p| *p == c.participant)),
                    )
                };
                let at = self
                    .contributions
                    .partition_point(|o| place(o) <= place(&c));
                self.contributions.insert(at, c);
            }
            Event::Summary(s) => {
                self.summaries.insert(s.round(), s);
            }
            Event::Verdicts { round, verdicts } => {
                self.verdicts.insert(round, verdicts);
            }
            Event::Usage { tokens, .. } => {
                self.tokens_used = self.tokens_used.saturating_add(tokens)
            }
            Event::Reserve {
                round,
                call,
                what,
                tokens,
                retry_of,
            } => {
                self.tokens_used = self.tokens_used.saturating_add(tokens);
                self.reservations.insert(
                    call,
                    Reservation {
                        round,
                        what,
                        tokens,
                        handle: None,
                        settled: None,
                        retry_of,
                        charged: None,
                    },
                );
            }
            Event::Bind { call, handle } => {
                if let Some(r) = self.reservations.get_mut(&call) {
                    r.handle = Some(handle);
                }
            }
            Event::Settle {
                call,
                tokens,
                charged,
                unsent,
            } => {
                if let Some(r) = self.reservations.get_mut(&call) {
                    if r.settled.is_none() {
                        r.charged = charged;
                        self.tokens_used = self
                            .tokens_used
                            .saturating_sub(r.tokens)
                            .saturating_add(tokens);
                        r.settled = Some(tokens);
                        if !unsent && r.charged.is_none() {
                            self.replies.insert(call, self.last_seq);
                        }
                    }
                }
            }
            Event::ToolApproval { req, tool, verdict } => {
                self.tool_approvals
                    .push(ToolApproval { req, tool, verdict });
            }
            Event::Flags {
                round,
                owner_only_disagreement,
                pending_approval,
            } => {
                self.flags
                    .insert(round, (owner_only_disagreement, pending_approval));
            }
            Event::Gate { round, outcome } => {
                self.gates.insert(round, outcome);
            }
            Event::Closed { outcome, text } => self.closed = Some((outcome, text)),
        }
    }

    /// The allowed tools whose first call the owner approved for THIS
    /// discussion (#1039): the latest decision of each tool wins, so a later
    /// denial or expiry takes the grant back. Empty once the discussion is
    /// stopped, finishing or closed (the grant ends with it), and for a tool
    /// the contract does not allow. It lives in this state only, so no other
    /// discussion, session or process ever inherits it.
    pub fn tool_grants(&self) -> BTreeSet<String> {
        let open = matches!(
            self.next(),
            Next::Contribute { .. }
                | Next::Summarize { .. }
                | Next::Check { .. }
                | Next::Decide { .. }
        );
        let Some(c) = self.contract.as_ref().filter(|_| open) else {
            return BTreeSet::new();
        };
        let mut last: BTreeMap<&str, ToolVerdict> = BTreeMap::new();
        for a in &self.tool_approvals {
            last.insert(a.tool.as_str(), a.verdict);
        }
        last.into_iter()
            .filter(|(t, v)| *v == ToolVerdict::Allow && c.tools.iter().any(|x| x == t))
            .map(|(t, _)| t.to_string())
            .collect()
    }

    /// The participants who speak in `round`: the latest roster at or before
    /// it, else the contract's.
    pub fn roster(&self, round: u32) -> Vec<String> {
        self.rosters
            .range(..=round)
            .next_back()
            .map(|(_, p)| p.clone())
            .or_else(|| self.contract.as_ref().map(|c| c.participants.clone()))
            .unwrap_or_default()
    }

    /// Contributions of `round`.
    pub fn round_contributions(&self, round: u32) -> Vec<Contribution> {
        self.contributions
            .iter()
            .filter(|c| c.round == round)
            .cloned()
            .collect()
    }

    /// Every contribution id so far.
    pub fn known_entries(&self) -> BTreeSet<String> {
        self.contributions.iter().map(|c| c.entry.clone()).collect()
    }

    /// What round `round` reads about the one before it.
    pub fn prior_summary(&self, round: u32) -> Option<&RoundSummary> {
        round.checked_sub(1).and_then(|r| self.summaries.get(&r))
    }

    /// The participant's latest contribution before `round`.
    pub fn own_previous(&self, participant: &str, round: u32) -> Option<&Contribution> {
        self.contributions
            .iter()
            .filter(|c| c.participant == participant && c.round < round)
            .max_by_key(|c| c.round)
    }

    /// The round being worked on: the latest with a contribution, else 1.
    pub fn current_round(&self) -> u32 {
        self.contributions
            .iter()
            .map(|c| c.round)
            .max()
            .unwrap_or(1)
    }

    /// The newest unsettled call of kind `what` in `round`, with its handle:
    /// what a resumed host finds of a call a crash interrupted.
    pub fn open_call(&self, round: u32, what: &str) -> Option<(String, Option<String>)> {
        self.reservations
            .iter()
            .filter(|(_, r)| r.round == round && r.what == what && r.settled.is_none())
            .max_by_key(|(id, _)| line_of(id))
            .map(|(id, r)| (id.clone(), r.handle.clone()))
    }

    /// The round a call may be reserved for: the one being worked on.
    pub(super) fn open_round(&self) -> Option<u32> {
        match self.next() {
            Next::Contribute { round, .. }
            | Next::Summarize { round, .. }
            | Next::Check { round }
            | Next::Decide { round } => Some(round),
            Next::NeedContract | Next::Finish { .. } | Next::Done => None,
        }
    }

    /// Rounds in a row, ending at the latest summarized one, whose digest
    /// added nothing. A round that did not hear the newest owner note ends
    /// the count: its silence says nothing about the note.
    pub fn stalled_rounds(&self) -> u32 {
        let mut n = 0;
        for (round, s) in self.summaries.iter().rev() {
            if s.delta_empty() && !self.note_unheard(*round) {
                n += 1;
            } else {
                break;
            }
        }
        n
    }

    /// Every participant and scribe call reserved after an owner note reads it.
    /// The claim-checker's request, built just before a note, may go out
    /// without it: the verdicts of a round that did not hear it do not count.
    ///
    /// Whether a contribution of `round` was, or may have been, asked for
    /// before the newest owner note was recorded (#1078). What counts is when
    /// its call was reserved, not when the reply landed.
    ///
    /// The ledger does not name the call a contribution came from, and two
    /// processes can drive one discussion, so every call of the participant
    /// that ended before the contribution is looked at: one reserved before
    /// the note may be its source. Not those that gave no reply: still open,
    /// or settled as `charged` or `unsent`, which only a failure is. What a
    /// call cost says nothing: a reply can report 0 tokens. A retry sends the
    /// text of the call it retries, so it is as old as that one.
    pub fn note_unheard(&self, round: u32) -> bool {
        let Some(note) = self.notes.last().map(|n| n.seq) else {
            return false;
        };
        self.contributions
            .iter()
            .filter(|c| c.round == round)
            .any(|c| {
                let landed = line_of(&c.entry).unwrap_or(0);
                landed < note
                    || self
                        .answered(round, &c.participant)
                        .any(|(asked, end)| asked < note && end < landed)
            })
    }

    /// The calls of `who` in `round` that had, or may have had, a reply: the
    /// ledger line each was first asked at and the one it was settled at.
    fn answered(&self, round: u32, who: &str) -> impl Iterator<Item = (u64, u64)> + '_ {
        let what = format!("participant-{who}");
        let calls = self.reservations.iter();
        calls
            .filter(move |(_, r)| r.round == round && r.what == what)
            .filter_map(|(id, r)| {
                let first = r.retry_of.as_deref().unwrap_or(id);
                Some((line_of(first)?, *self.replies.get(id)?))
            })
    }

    /// Whether an owner note recorded now would go unheard in `round`
    /// ([`State::note_unheard`]): somebody spoke in it, or was answered and
    /// the host died before the turn was written.
    pub fn spoken_in(&self, round: u32) -> bool {
        self.contributions.iter().any(|c| c.round == round)
            || self
                .roster(round)
                .iter()
                .any(|p| self.answered(round, p).next().is_some())
    }

    /// Whether `call` was reserved before the newest owner note.
    pub fn before_note(&self, call: &str) -> bool {
        let asked = line_of(call);
        let note = self.notes.last().map(|n| n.seq);
        asked.zip(note).is_some_and(|(asked, note)| asked < note)
    }

    /// Whether the discussion takes `text` as one more owner note: `Ok(false)`
    /// when its newest note already says it, an error when it has the most.
    pub fn takes_note(&self, text: &str) -> Result<bool, String> {
        if self.notes.last().is_some_and(|n| n.text == text) {
            return Ok(false);
        }
        if self.notes.len() >= MAX_OWNER_NOTES {
            return Err(format!(
                "this discussion already has {MAX_OWNER_NOTES} owner notes, the most it takes: \
                 start a new one"
            ));
        }
        Ok(true)
    }

    pub(super) fn gate_input(&self, round: u32) -> Option<GateInput<'_>> {
        let c = self.contract.as_ref()?;
        let (owner, pending) = self.flags.get(&round).copied().unwrap_or((false, false));
        // A round somebody spoke in without the owner's latest note cannot
        // report.
        let unheard = self.note_unheard(round);
        Some(GateInput {
            round,
            max_rounds: c.max_rounds,
            tokens_used: self.tokens_used,
            budget: c.budget_tokens,
            verdicts: self
                .verdicts
                .get(&round)
                .filter(|_| !unheard)
                .map(Vec::as_slice),
            stalled_rounds: self.stalled_rounds(),
            owner_only_disagreement: owner,
            pending_approval: pending,
        })
    }

    /// What must happen next.
    pub fn next(&self) -> Next {
        if self.closed.is_some() {
            return Next::Done;
        }
        if self.contract.is_none() {
            return Next::NeedContract;
        }
        // A stop recorded mid-round (a call that did not fit the budget)
        // ends the discussion wherever it was.
        if let Some((_, g)) = self.gates.iter().next_back() {
            if *g != Gate::Continue {
                return Next::Finish { outcome: *g };
            }
        }
        let round = self.current_round();
        let spoke: BTreeSet<&str> = self
            .contributions
            .iter()
            .filter(|c| c.round == round)
            .map(|c| c.participant.as_str())
            .collect();
        let missing: Vec<String> = self
            .roster(round)
            .into_iter()
            .filter(|p| !spoke.contains(p.as_str()))
            .collect();
        if !missing.is_empty() {
            return Next::Contribute { round, missing };
        }
        if !self.summaries.contains_key(&round) {
            let verbatim = is_small(&self.round_contributions(round));
            return Next::Summarize { round, verbatim };
        }
        if !self.verdicts.contains_key(&round) {
            return Next::Check { round };
        }
        match self.gates.get(&round) {
            None => Next::Decide { round },
            Some(Gate::Continue) => {
                let next = round + 1;
                Next::Contribute {
                    round: next,
                    missing: self.roster(next),
                }
            }
            Some(outcome) => Next::Finish { outcome: *outcome },
        }
    }
}
