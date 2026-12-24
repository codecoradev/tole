//! The turns of a round (#902), for both engines.
//!
//! - **Sequential** (the default): one participant's turn is asked, settled
//!   and written before the next one is asked.
//! - **Parallel** (`Contract::parallel`): every missing inline participant is
//!   asked at the same time. All calls are reserved together, or none is; at
//!   most [`MAX_IN_FLIGHT`] run at once and they start [`STAGGER`] apart. The
//!   turns are written in contract order: when the calls in flight are back,
//!   each one that is done and has no unfinished one before it.
//!
//! Both are [`Driver::turns`], over one turn or over all of them, so budget,
//! retry, web searches and sanitizer are the same code. A participant is asked
//! the same thing by either engine: the contract, the digest of the previous
//! round and its own last turn, never a turn of the round in progress.
//!
//! A crash while calls are in flight leaves their reservations counted at the
//! estimate; a resume asks only the participants whose turn is not written.
//! Two kinds of answers can be lost that way, asked and paid for again:
//! - Calls are settled when all of them are back ([`in_flight`]). A host that
//!   dies before that loses every answer it has received, all but one at worst.
//! - A turn that is done waits for one before it which still searches the web
//!   or retries: a crash, a stop or a ledger error in that time loses it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tole_core::discussion_log::{Ask, Next, State};
use tole_core::provider::ProviderOutput;

use super::host::{context, estimate, send, Driver, Sent, PARTICIPANT_REPLY_TOKENS};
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
    /// What the turn came to: its text, or why there is none.
    end: Option<Result<String, String>>,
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

    /// Runs `turns` to their ends and writes them in the order given. Calls go
    /// out in waves: one for every turn that still needs one (its first, the
    /// retry of a timeout, the one after a web search). A wave is reserved as
    /// a whole, sent, joined and settled before anything else happens.
    ///
    /// The requests hold the notes of `st`. When there are more, the open
    /// turns are asked anew with them, keeping what they found on the web
    /// (#1078). After each wave the turns that can be are written
    /// ([`Driver::write_ready`]). When a wave does not fit the budget, the
    /// others that ended are written before the escalation is recorded.
    ///
    /// A turn that failed is an error after the others are written, so a
    /// resume asks only for what is missing.
    fn turns(&self, st: &State, round: u32, mut turns: Vec<Turn<'_>>) -> Result<(), String> {
        let mut held = st.notes.len();
        loop {
            self.write_ready(round, &mut turns)?;
            let st = self.log.state()?;
            if stopped(&st) {
                return Ok(());
            }
            let mut open: Vec<&mut Turn<'_>> =
                turns.iter_mut().filter(|t| t.end.is_none()).collect();
            if open.is_empty() {
                return self.write(round, &mut turns);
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
                let written = self.write(round, &mut turns);
                // More than any budget, so that the escalation is recorded
                // also when it is the pot that cannot fit the wave.
                let asks = [Ask {
                    tokens: u64::MAX,
                    retry_of: None,
                    ..asks[0].clone()
                }];
                let _ = self.log.reserve_all(round, &asks, (self.now)())?;
                if let Err(e) = written {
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
            let sent = {
                let jobs: Vec<_> = open.iter().zip(&webs).collect();
                in_flight(jobs.len(), self.stagger, |i| {
                    // The owner's stop holds back every call not yet started.
                    if self.log.state().is_ok_and(|st| stopped(&st)) {
                        return None;
                    }
                    let (t, web) = &jobs[i];
                    let make = web.map_or(&self.make, |w| &w.make);
                    Some(send(make, t.model, &t.asked()))
                })
            };
            // Every call is settled, also when one cannot be: a call that ran
            // and is not settled would stay counted at its estimate.
            let mut first = None;
            let mut outs = Vec::with_capacity(open.len());
            for ((call, ask), sent) in calls.iter().zip(&asks).zip(sent) {
                let done = match sent {
                    Some(sent) => self.settle(call, ask.tokens, sent).map(|r| outs.push(r)),
                    None => self.log.settle_unsent(call, (self.now)()),
                };
                if let Err(e) = done {
                    first.get_or_insert(e);
                }
            }
            if let Some(e) = first {
                return Err(e);
            }
            if stopped(&self.log.state()?) {
                // The ledger takes no turn after a stop; the caller closes.
                return Ok(());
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
                    Ok(call) => {
                        t.retry_of = None;
                        t.wants = Some(call);
                    }
                }
            }
            // Before the searches: they take time too.
            self.write_ready(round, &mut turns)?;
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
                        t.end = Some(Ok(t.search.signed(text, contract, &self.secrets)));
                    }
                }
            }
        }
    }

    /// Writes the turns that ended and have no unfinished one before them, and
    /// drops them from `turns`. A failed one is no obstacle: it is written when
    /// a resume has its turn, after the others.
    fn write_ready(&self, round: u32, turns: &mut Vec<Turn<'_>>) -> Result<(), String> {
        let mut i = 0;
        while let Some(t) = turns.get(i) {
            match &t.end {
                None => break,
                Some(Err(_)) => i += 1,
                Some(Ok(text)) => {
                    match self.record(round, t.who, text) {
                        Err(_) if stopped(&self.log.state()?) => return Ok(()),
                        done => done?,
                    }
                    turns.remove(i);
                }
            }
        }
        Ok(())
    }

    /// Writes the turns that ended, in order; the first that failed is the
    /// error.
    fn write(&self, round: u32, turns: &mut [Turn<'_>]) -> Result<(), String> {
        let mut first = None;
        for t in turns {
            match t.end.take() {
                Some(Ok(text)) => self.record(round, t.who, &text)?,
                Some(Err(e)) => {
                    first.get_or_insert(format!("{}'s turn in round {round}: {e}", t.who));
                }
                None => {}
            }
        }
        first.map_or(Ok(()), Err)
    }
}

/// Whether the outcome is decided, by the owner's stop above all: no call
/// starts and no turn is written any more.
fn stopped(st: &State) -> bool {
    matches!(st.next(), Next::Finish { .. } | Next::Done)
}

/// Runs `call(0..n)`, at most [`MAX_IN_FLIGHT`] at once, each started `stagger`
/// after the one before, and returns the answers in order once all are back:
/// `None` for a call that was not made.
fn in_flight(
    n: usize,
    stagger: Duration,
    call: impl Fn(usize) -> Option<Sent> + Sync,
) -> Vec<Option<Sent>> {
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
                *answers[i].lock().unwrap_or_else(|e| e.into_inner()) = sent;
            });
        }
    });
    answers
        .into_iter()
        .map(|a| a.into_inner().unwrap_or_else(|e| e.into_inner()))
        .collect()
}
