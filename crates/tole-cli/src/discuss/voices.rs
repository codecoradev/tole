//! The turns of a round (#902), for both engines.
//!
//! - **Sequential** (the default): one participant's turn is asked, settled
//!   and written before the next one is asked.
//! - **Parallel** (`Contract::parallel`): every missing inline participant is
//!   asked at the same time. All calls are reserved together, or none is; at
//!   most [`MAX_IN_FLIGHT`] run at once and they start [`STAGGER`] apart. Each
//!   call is settled, and its turn written, when its answer arrives (#1585);
//!   the state puts the turns of a round in contract order.
//!
//! Both are [`Driver::turns`], over one turn or over all of them, so budget,
//! retry, web searches and sanitizer are the same code. A participant is asked
//! the same thing by either engine: the contract, the digest of the previous
//! round and its own last turn, never a turn of the round in progress.
//!
//! A crash while calls are in flight leaves their reservations counted at the
//! estimate; a resume asks only the participants whose turn is not written.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tole_core::discussion_log::{Ask, Next, State};
use tole_core::provider::{ProviderError, ProviderOutput};

use super::host::{context, estimate, send, Driver, PARTICIPANT_REPLY_TOKENS};
use super::web::{offer_tokens, Search, Web};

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
    /// The web results it was shown, for the user text of its next call.
    found: String,
    /// The timed-out call the next one retries (#756).
    retry_of: Option<String>,
    search: Search,
    /// The tool call it answered with, until it is looked at.
    wants: Option<ProviderOutput>,
    /// What the turn came to: written, or why there is none.
    end: Option<Result<(), String>>,
}

/// What came of one call of a wave, once it is settled.
enum Came {
    /// Not made: the discussion ended, or its ledger failed, before.
    Held,
    /// It was the turn's text, which is written.
    Written,
    Wants(ProviderOutput),
    Failed(ProviderError),
}

impl Turn<'_> {
    /// The request with what was found so far.
    fn asked(&self) -> Request {
        let mut r = self.request.clone();
        r[1].1.push_str(&self.found);
        r
    }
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
                found: String::new(),
                retry_of: None,
                search: Search::default(),
                wants: None,
                end: None,
            });
        }
        self.turns(st, round, turns)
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
        let before = (st.prior_summary(round), st.own_previous(who, round));
        let req = self.voice_request(contract, round, who, before, &context(st, &background));
        Ok((req, voice.model.as_deref()))
    }

    /// Runs `turns` to their ends. Calls go out in waves: one for every turn
    /// that still needs one (its first, the retry of a timeout, the one after
    /// a web search). A wave is reserved as a whole; each of its calls is
    /// settled, and the turn it ends written, when its answer is there (#1585).
    /// Retries and searches wait for the whole wave.
    ///
    /// The requests hold the notes of `st`. When there are more, the open
    /// turns are asked anew with them, keeping what they found on the web
    /// (#1078).
    ///
    /// A turn that failed is an error once the others are done ([`failed`]).
    fn turns(&self, st: &State, round: u32, mut turns: Vec<Turn<'_>>) -> Result<(), String> {
        let mut held = st.notes.len();
        loop {
            let st = self.log.state()?;
            if stopped(&st) {
                return Ok(());
            }
            let mut open: Vec<&mut Turn<'_>> =
                turns.iter_mut().filter(|t| t.end.is_none()).collect();
            if open.is_empty() {
                return failed(round, &turns);
            }
            if st.notes.len() != held {
                held = st.notes.len();
                for t in &mut open {
                    t.request = self.request(&st, round, t.who)?.0;
                    t.retry_of = None;
                }
            }
            // The searches each has left: the tool is offered, and its
            // definition paid for, only while there is one.
            let left: Vec<u32> = open.iter().map(|t| Search::left(&st, t.who)).collect();
            let asks: Vec<Ask> = open
                .iter()
                .zip(&left)
                .map(|(t, left)| Ask {
                    what: format!("participant-{}", t.who),
                    tokens: estimate(&t.asked(), PARTICIPANT_REPLY_TOKENS) + offer_tokens(*left),
                    retry_of: t.retry_of.clone(),
                })
                .collect();
            let sum = asks.iter().fold(0u64, |n, a| n.saturating_add(a.tokens));
            let calls = if sum > self.pot.left() {
                None
            } else {
                self.log.try_reserve_all(round, &asks, (self.now)())?
            };
            let Some(calls) = calls else {
                // More than any budget, so that the escalation is recorded
                // also when it is the pot that cannot fit the wave.
                let asks = [Ask {
                    tokens: u64::MAX,
                    retry_of: None,
                    ..asks[0].clone()
                }];
                let _ = self.log.reserve_all(round, &asks, (self.now)())?;
                if let Err(e) = failed(round, &turns) {
                    self.note(e);
                }
                return Ok(());
            };
            // Whether a note overtook the requests, which are then given back.
            let st = self.log.state()?;
            if st.notes.len() != held {
                for call in &calls {
                    self.log.settle_unsent(call, (self.now)())?;
                }
                continue;
            }
            let contract = st.contract.as_ref().ok_or("no contract")?;
            let webs: Vec<Option<&Web>> = left
                .iter()
                .map(|left| self.web.as_ref().filter(|_| *left > 0))
                .collect();
            let broken = AtomicBool::new(false);
            let came = in_flight(open.len(), self.stagger, |i| {
                let (t, call) = (&open[i], &calls[i]);
                // The owner's stop, or a ledger that takes no more, holds back
                // every call not yet started.
                if broken.load(Ordering::SeqCst) || self.log.state().is_ok_and(|st| stopped(&st)) {
                    return self
                        .log
                        .settle_unsent(call, (self.now)())
                        .map(|()| Came::Held);
                }
                let make = webs[i].map_or(&self.make, |w| &w.make);
                let sent = send(make, t.model, &t.asked());
                let came = self
                    .settle(call, asks[i].tokens, sent)
                    .and_then(|out| match out {
                        Ok(ProviderOutput::Final { text }) => {
                            let text = t.search.signed(text, contract, &self.secrets);
                            self.keep(round, t.who, &text).map(|()| Came::Written)
                        }
                        Ok(call) => Ok(Came::Wants(call)),
                        Err(e) => Ok(Came::Failed(e)),
                    });
                broken.fetch_or(came.is_err(), Ordering::SeqCst);
                came
            });
            // By now every call is settled that can be: one that ran and is
            // not would stay counted at its estimate.
            let came = came.into_iter().collect::<Result<Vec<Came>, String>>()?;
            if stopped(&self.log.state()?) {
                // The ledger takes no turn after a stop; the caller closes.
                return Ok(());
            }
            for ((t, call), came) in open.iter_mut().zip(calls).zip(came) {
                match came {
                    Came::Held => {}
                    Came::Written => t.end = Some(Ok(())),
                    Came::Wants(call) => {
                        t.retry_of = None;
                        t.wants = Some(call);
                    }
                    Came::Failed(e)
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
                    Came::Failed(e) => t.end = Some(Err(self.failure(&e))),
                }
            }
            for t in &mut turns {
                let Some(call) = t.wants.take() else {
                    continue;
                };
                let more = match &self.web {
                    Some(w) if contract.web_searches > 0 => {
                        match self.search(round, t.who, w, &mut t.search, call) {
                            // A stop during the search before this one: the
                            // caller closes.
                            Err(_) if stopped(&self.log.state()?) => return Ok(()),
                            found => found?,
                        }
                    }
                    _ => None,
                };
                match more {
                    Some(block) => t.found.push_str(&format!("\n\n{block}")),
                    None => {
                        let text = t.search.gave_up();
                        let text = t.search.signed(text, contract, &self.secrets);
                        self.keep(round, t.who, &text)?;
                        t.end = Some(Ok(()));
                    }
                }
            }
        }
    }

    /// Writes a turn that ended. After a stop the ledger takes none, which is
    /// no error: the caller closes.
    fn keep(&self, round: u32, who: &str, text: &str) -> Result<(), String> {
        match self.record(round, who, text) {
            Err(_) if stopped(&self.log.state()?) => Ok(()),
            done => done,
        }
    }
}

/// The first turn that failed, as the error of the round. The others are
/// written, so a resume asks only for what is missing.
fn failed(round: u32, turns: &[Turn<'_>]) -> Result<(), String> {
    turns.iter().try_for_each(|t| match &t.end {
        Some(Err(e)) => Err(format!("{}'s turn in round {round}: {e}", t.who)),
        _ => Ok(()),
    })
}

/// Whether the outcome is decided, by the owner's stop above all: no call
/// starts and no turn is written any more.
fn stopped(st: &State) -> bool {
    matches!(st.next(), Next::Finish { .. } | Next::Done)
}

/// Runs `call(0..n)`, at most [`MAX_IN_FLIGHT`] at once, each started `stagger`
/// after the one before, and returns what they gave, in order.
fn in_flight<T: Send>(n: usize, stagger: Duration, call: impl Fn(usize) -> T + Sync) -> Vec<T> {
    if n == 1 {
        return vec![call(0)];
    }
    let next = AtomicUsize::new(0);
    let gate = Mutex::new(());
    let answers: Vec<Mutex<Option<T>>> = (0..n).map(|_| Mutex::new(None)).collect();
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
                let came = call(i);
                *answers[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(came);
            });
        }
    });
    answers
        .into_iter()
        .filter_map(|a| a.into_inner().unwrap_or_else(|e| e.into_inner()))
        .collect()
}
