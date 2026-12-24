//! Reservations: every provider call and web search is written to the ledger,
//! against its budget, before it runs.

use super::{short_id, DiscussionLog, Event, Reserve, State, MAX_WHAT_CHARS};
use crate::discussion::{Gate, Reason};

/// One call of a batch ([`DiscussionLog::reserve_all`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub what: String,
    pub tokens: u64,
    /// The timed-out call this one retries (#756).
    pub retry_of: Option<String>,
}

/// What a participant's web searches are recorded as.
fn search_kind(who: &str) -> String {
    format!("web-{who}")
}

impl State {
    /// Web searches `who` has started in this discussion (#902). One that
    /// failed, or that a crash cut off, counts.
    pub fn searches(&self, who: &str) -> u32 {
        let what = search_kind(who);
        let n = self.reservations.values().filter(|r| r.what == what);
        u32::try_from(n.count()).unwrap_or(u32::MAX)
    }
}

impl DiscussionLog {
    /// Reserve `tokens` for a provider call of kind `what` (a short id such
    /// as `participant-<name>`, `scribe` or `checker`) in the round being
    /// worked on, before the call runs. When it does not fit what is left of
    /// the budget, nothing is reserved and the budget escalation is recorded
    /// instead ([`Reserve::Stop`]).
    pub fn reserve(
        &self,
        round: u32,
        what: &str,
        tokens: u64,
        now: u64,
    ) -> Result<Reserve, String> {
        self.reserve_one(round, what, tokens, None, now)
    }

    /// [`DiscussionLog::reserve`] for the ONE retry of call `of` after it
    /// timed out (#756). It is charged and stopped exactly like any call (a
    /// retry that does not fit records the budget escalation), and is
    /// recorded with `retry_of` as the audit note. The ledger itself keeps
    /// the retry single: `of` must be a settled call of the same round and
    /// kind that is not itself a retry and has not been retried before.
    pub fn reserve_retry(
        &self,
        round: u32,
        what: &str,
        tokens: u64,
        of: &str,
        now: u64,
    ) -> Result<Reserve, String> {
        self.reserve_one(round, what, tokens, Some(of), now)
    }

    fn reserve_one(
        &self,
        round: u32,
        what: &str,
        tokens: u64,
        retry_of: Option<&str>,
        now: u64,
    ) -> Result<Reserve, String> {
        let ask = Ask {
            what: what.to_string(),
            tokens,
            retry_of: retry_of.map(str::to_string),
        };
        Ok(match self.reserve_all(round, &[ask], now)? {
            Ok(calls) => Reserve::Go(calls.into_iter().next().ok_or("nothing was reserved")?),
            Err(outcome) => Reserve::Stop(outcome),
        })
    }

    /// Reserves calls that will run at the same time (#902), all or none: the
    /// call ids in the order asked, or the budget escalation, recorded, when
    /// what is left does not cover the sum. No call of a batch may start
    /// before this returns, so calls in flight can never spend more than what
    /// was left.
    pub fn reserve_all(
        &self,
        round: u32,
        asks: &[Ask],
        now: u64,
    ) -> Result<Result<Vec<String>, Gate>, String> {
        self.batch(round, asks, true, now)
    }

    /// [`DiscussionLog::reserve_all`] that records nothing when the batch does
    /// not fit (`None`): the caller first writes the turns it holds, which the
    /// ledger refuses after the escalation, and then records that.
    pub fn try_reserve_all(
        &self,
        round: u32,
        asks: &[Ask],
        now: u64,
    ) -> Result<Option<Vec<String>>, String> {
        self.batch(round, asks, false, now).map(Result::ok)
    }

    fn batch(
        &self,
        round: u32,
        asks: &[Ask],
        escalate: bool,
        now: u64,
    ) -> Result<Result<Vec<String>, Gate>, String> {
        for (i, a) in asks.iter().enumerate() {
            if !short_id(&a.what, MAX_WHAT_CHARS, false) {
                return Err(format!(
                    "call kind {:?}: a short id of a-z, 0-9 and '-'",
                    a.what
                ));
            }
            if asks[..i].iter().any(|b| b.what == a.what) {
                return Err(format!("{} is asked twice in one batch", a.what));
            }
        }
        let _guard = self.lock()?;
        let mut st = self.state()?;
        let next = st.next();
        if st.open_round() != Some(round) {
            return Err(Self::refuse(&next, &format!("a call in round {round}")));
        }
        for a in asks {
            retry_ok(&st, round, a)?;
        }
        let c = st.contract.as_ref().ok_or("no contract")?;
        let sum = asks
            .iter()
            .fold(st.tokens_used, |n, a| n.saturating_add(a.tokens));
        if sum > c.budget_tokens {
            let outcome = Gate::Escalate(Reason::Budget);
            if escalate {
                self.append(&st, Event::Gate { round, outcome }, now)?;
            }
            return Ok(Err(outcome));
        }
        let mut calls = Vec::with_capacity(asks.len());
        for a in asks {
            let call = format!("c{}", st.last_seq + 1);
            let event = Event::Reserve {
                round,
                call: call.clone(),
                what: a.what.clone(),
                tokens: a.tokens,
                retry_of: a.retry_of.clone(),
            };
            self.append(&st, event.clone(), now)?;
            st.apply(event);
            calls.push(call);
        }
        Ok(Ok(calls))
    }

    /// Reserves one web search of participant `who` (#902): its call id, to be
    /// settled with 0 tokens when the search is over, or `None` when the
    /// contract's searches for this participant are used up. That is no
    /// escalation: the participant goes on without the web.
    pub fn reserve_search(
        &self,
        round: u32,
        who: &str,
        now: u64,
    ) -> Result<Option<String>, String> {
        let _guard = self.lock()?;
        let st = self.state()?;
        if st.open_round() != Some(round) {
            return Err(Self::refuse(
                &st.next(),
                &format!("a web search in round {round}"),
            ));
        }
        let c = st.contract.as_ref().ok_or("no contract")?;
        if !c.participants.iter().any(|p| p == who) {
            return Err(format!("`{who}` is not a participant of this discussion"));
        }
        if st.searches(who) >= c.web_searches {
            return Ok(None);
        }
        let call = format!("c{}", st.last_seq + 1);
        self.append(
            &st,
            Event::Reserve {
                round,
                call: call.clone(),
                what: search_kind(who),
                tokens: 0,
                retry_of: None,
            },
            now,
        )?;
        Ok(Some(call))
    }
}

/// Whether the call `a` names as its first try can be retried by it.
fn retry_ok(st: &State, round: u32, a: &Ask) -> Result<(), String> {
    let Some(of) = &a.retry_of else {
        return Ok(());
    };
    let first = st
        .reservations
        .get(of)
        .ok_or_else(|| format!("no call {of} to retry"))?;
    if first.round != round || first.what != a.what {
        return Err(format!(
            "call {of} is not a {} call of round {round}",
            a.what
        ));
    }
    if first.settled.is_none() {
        return Err(format!("call {of} has not settled; it cannot be retried"));
    }
    if first.retry_of.is_some() {
        return Err(format!("call {of} is itself a retry; it is not retried"));
    }
    if st
        .reservations
        .values()
        .any(|r| r.retry_of.as_ref() == Some(of))
    {
        return Err(format!("call {of} was already retried once"));
    }
    Ok(())
}
