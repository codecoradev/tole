//! The turns of a round (#902), for both engines.
//!
//! - **Sequential** (the default): one participant's turn is asked, settled
//!   and written before the next one is asked.
//! - **Parallel** (`Contract::parallel`): every missing inline participant is
//!   asked at the same time. All calls are reserved together, or none is; at
//!   most [`MAX_IN_FLIGHT`] run at once and they start [`STAGGER`] apart; the
//!   ledger is written only when all are back, in contract order.
//!
//! Both are [`Driver::turns`], over one turn or over all of them, so budget,
//! retry, web searches and sanitizer are the same code. A participant is asked
//! the same thing by either engine: the contract, the digest of the previous
//! round and its own last turn, never a turn of the round in progress.
//!
//! A crash while calls are in flight leaves their reservations counted at the
//! estimate; a resume asks only the participants whose turn is not written.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tole_core::discussion::participant_request_in;
use tole_core::discussion_log::{Ask, State};
use tole_core::provider::ProviderOutput;

use super::host::{context, estimate, send, Driver, Failed, Sent, PARTICIPANT_REPLY_TOKENS};
use super::web::{Search, Web};

/// Most provider calls the parallel engine has in flight at once.
pub const MAX_IN_FLIGHT: usize = 4;

/// Time between two calls the parallel engine starts, so a round of many
/// participants does not hit a provider's rate limit in one burst.
pub const STAGGER: Duration = Duration::from_millis(250);

/// The system and user text of one call.
type Request = Vec<(&'static str, String)>;

/// One inline participant's turn in progress.
struct Turn<'a> {
    who: &'a str,
    model: Option<&'a str>,
    request: Request,
    /// The timed-out call the next one retries (#756).
    retry_of: Option<String>,
    search: Search,
    /// What the turn came to: its text, or why there is none.
    end: Option<Result<String, String>>,
}

impl Driver {
    /// Asks the `missing` participants of `round`: the first one, or with the
    /// parallel engine all of them. An independent participant is a child
    /// process with its own turn, and always runs alone.
    pub(super) fn contribute(
        &self,
        st: &State,
        round: u32,
        missing: &[String],
    ) -> Result<(), String> {
        let contract = st.contract.as_ref().ok_or("no contract")?;
        let first = missing.first().ok_or("no participant is missing")?;
        let inline = |w: &&String| !self.independent.contains_key(*w);
        let mut asked: Vec<&String> = missing.iter().filter(inline).collect();
        if !contract.parallel || asked.is_empty() {
            asked = vec![first];
        }
        let mut turns = Vec::with_capacity(asked.len());
        for who in asked {
            let (request, model) = self.request(st, round, who)?;
            if let Some(runner) = self.independent.get(who) {
                let text = self.independent_turn(st, round, who, &request, runner.as_ref())?;
                let text = text.map(|t| Search::default().signed(t, contract, &self.secrets));
                return text.map_or(Ok(()), |t| self.record(round, who, &t));
            }
            turns.push(Turn {
                who,
                model,
                request,
                retry_of: None,
                search: Search::default(),
                end: None,
            });
        }
        self.turns(round, st.notes.len(), turns)
    }

    /// What `who` is asked in `round`, and the model of its profile.
    fn request(
        &self,
        st: &State,
        round: u32,
        who: &str,
    ) -> Result<(Request, Option<&str>), String> {
        let contract = st.contract.as_ref().ok_or("no contract")?;
        let voice = self.voices.get(who).ok_or_else(|| {
            format!("participant `{who}` has no profile here (was it removed from the config?)")
        })?;
        // An independent reviewer reads the files itself with its read-only
        // tools (the contract names them); an inline voice is shown excerpts.
        let background = if self.independent.contains_key(who) {
            std::sync::Arc::default()
        } else {
            self.background(contract)?
        };
        let mut req = participant_request_in(
            contract,
            round,
            who,
            st.prior_summary(round),
            st.own_previous(who, round),
            &context(st, &background),
        );
        if let Some(persona) = &voice.persona {
            req[0].1 = format!(
                "{}\n\nYour role, `{who}`, as the owner describes it:\n{}",
                req[0].1,
                self.secrets.redact(persona)
            );
        }
        Ok((req, voice.model.as_deref()))
    }

    /// Runs `turns` to their ends and writes them in the order given. Calls go
    /// out in waves: one for every turn that still needs one (its first, the
    /// retry of a timeout, the one after a web search). A wave is reserved as
    /// a whole, sent, joined and settled before anything else happens.
    ///
    /// The requests hold `held` owner notes. Once there are more, no wave is
    /// sent: the ended turns are written and the others are asked anew, with
    /// the note, from the start (#1078).
    ///
    /// A turn that failed is an error after the others are written, so a
    /// resume asks only for what is missing.
    fn turns(&self, round: u32, held: usize, mut turns: Vec<Turn<'_>>) -> Result<(), String> {
        loop {
            let mut open: Vec<&mut Turn<'_>> =
                turns.iter_mut().filter(|t| t.end.is_none()).collect();
            if open.is_empty() || self.note_came(held)? {
                break;
            }
            let asks: Vec<Ask> = open
                .iter()
                .map(|t| Ask {
                    what: format!("participant-{}", t.who),
                    tokens: estimate(&t.request, PARTICIPANT_REPLY_TOKENS),
                    retry_of: t.retry_of.clone(),
                })
                .collect();
            let Some(calls) = self.admit_all(round, &asks)? else {
                return Ok(());
            };
            if self.note_came(held)? {
                for call in &calls {
                    self.log.settle_unsent(call, (self.now)())?;
                }
                break;
            }
            // Whether each may still search, from the ledger.
            let st = self.log.state()?;
            let contract = st.contract.as_ref().ok_or("no contract")?;
            let webs: Vec<Option<&Web>> = open
                .iter()
                .map(|t| self.web.as_ref().filter(|_| Search::left(&st, t.who) > 0))
                .collect();
            let sent = {
                let jobs: Vec<_> = open.iter().zip(&webs).collect();
                in_flight(jobs.len(), self.stagger, |i| {
                    let (t, web) = &jobs[i];
                    let make = web.map_or(&self.make, |w| &w.make);
                    send(make, t.model, &t.request)
                })
            };
            // Every call is settled, also when one cannot be: a call that ran
            // and is not settled would stay counted at its estimate.
            let mut first = None;
            let mut outs = Vec::with_capacity(open.len());
            for ((call, ask), sent) in calls.iter().zip(&asks).zip(sent) {
                match self.settle(call, ask.tokens, sent) {
                    Ok(out) => outs.push(out),
                    Err(e) => {
                        first.get_or_insert(e);
                    }
                }
            }
            if let Some(e) = first {
                return Err(e);
            }
            for ((t, call), out) in open.iter_mut().zip(calls).zip(outs) {
                match out {
                    Err(e)
                        if t.retry_of.is_none() && tole_core::failover::is_timeout_error(&e.0) =>
                    {
                        self.note(format!(
                            "round {round}: the participant-{} call timed out; retrying it once",
                            t.who
                        ));
                        t.retry_of = Some(call);
                    }
                    // A turn the model cannot give is a hard error for a voice:
                    // the round needs it. The ledger stays resumable.
                    Err(e) => t.end = Some(Err(self.failure(&e))),
                    Ok(ProviderOutput::Final { text }) => {
                        t.end = Some(Ok(t.search.signed(text, contract, &self.secrets)));
                    }
                    Ok(asked) => {
                        t.retry_of = None;
                        let more = match &self.web {
                            Some(w) if contract.web_searches > 0 => {
                                self.search(round, t.who, w, &mut t.search, asked)?
                            }
                            _ => None,
                        };
                        match more {
                            Some(block) => t.request[1].1.push_str(&format!("\n\n{block}")),
                            None => {
                                t.end =
                                    Some(Ok(format!("(no contribution: {})", Failed::TOOL_CALL)))
                            }
                        }
                    }
                }
            }
        }
        let mut first = None;
        for t in turns {
            match t.end {
                Some(Ok(text)) => self.record(round, t.who, &text)?,
                Some(Err(e)) => {
                    first.get_or_insert(format!("{}'s turn in round {round}: {e}", t.who));
                }
                None => {}
            }
        }
        first.map_or(Ok(()), Err)
    }

    /// Reserves one wave, all or none: `None` when it does not fit (the
    /// escalation is then recorded).
    fn admit_all(&self, round: u32, asks: &[Ask]) -> Result<Option<Vec<String>>, String> {
        let sum = asks.iter().fold(0u64, |n, a| n.saturating_add(a.tokens));
        let now = (self.now)();
        let reserved = if sum > self.pot.left() {
            // The pot cannot fit it: ask for more than any budget, so the
            // ledger records the escalation.
            let mut asks = asks.to_vec();
            asks[0].tokens = u64::MAX;
            self.log.reserve_all(round, &asks, now)?
        } else {
            self.log.reserve_all(round, asks, now)?
        };
        Ok(reserved.ok())
    }
}

/// Runs `call(0..n)`, at most [`MAX_IN_FLIGHT`] at once, each started `stagger`
/// after the one before, and returns the answers in order once all are back.
fn in_flight(n: usize, stagger: Duration, call: impl Fn(usize) -> Sent + Sync) -> Vec<Sent> {
    if n == 1 {
        return vec![call(0)];
    }
    let next = AtomicUsize::new(0);
    let gate = Mutex::new(());
    let answers: Vec<Mutex<Option<Sent>>> = (0..n).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..n.min(MAX_IN_FLIGHT) {
            s.spawn(|| loop {
                let i = {
                    // Held while waiting, so starts are spaced across threads.
                    let _start = gate.lock().unwrap_or_else(|e| e.into_inner());
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if i >= n {
                        return;
                    }
                    if i > 0 {
                        std::thread::sleep(stagger);
                    }
                    i
                };
                let sent = call(i);
                *answers[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(sent);
            });
        }
    });
    answers
        .into_iter()
        .map(|a| {
            // Always there: a panic in a call has already left the scope.
            let a = a.into_inner().unwrap_or_else(|e| e.into_inner());
            a.unwrap_or_else(|| {
                let lost = tole_core::provider::ProviderError("the call was lost".into());
                (None, Err(lost))
            })
        })
        .collect()
}
