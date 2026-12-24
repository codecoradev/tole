//! `tole discuss resume --note` (#1078): the owner continues a discussion with
//! something to add.
//!
//! - **Open** (interrupted): the note is one ledger record, and every call
//!   after it reads it, fenced as data like the question.
//! - **Closed**: a closed ledger is never written again. The note starts a new
//!   discussion with the old one's contract (question, criteria, participants,
//!   files, tools, round limit) that names the old one and carries its last
//!   round. Its budget is what the ORIGINAL budget has left, so a chain of
//!   continuations never spends more than the owner first allowed, and a
//!   closed discussion is continued once: the new id follows from the old one
//!   and the ledger takes one contract per id, so two notes at once cannot
//!   both spend what is left.
//!
//! A note changes nothing else: no tool, participant, file, budget or limit.

use std::sync::Arc;

use tole_core::advisor::Budget;
use tole_core::discussion::{
    clean_note, earlier_summary, sanitize, sha256_hex, Context, Continues, Contract, OwnerNote,
    MAX_OWNER_NOTES,
};
use tole_core::discussion_log::{DiscussionLog, Next, State};

use super::host::{self, Driver, Independent};
use super::{helper_tools, table, web, Env, Ready};

/// Most ids tried for a continuation: the first free or already continuing
/// one is taken, and only an id the owner typed can stand in the way.
const MAX_ID_TRIES: u32 = 100;

/// The first record of a discussion that continues a closed one.
struct Continuation {
    contract: Contract,
    continues: Continues,
    notes: Vec<String>,
}

struct Planned {
    driver: Driver,
    id: String,
    /// `None`: the note goes on the open discussion `id`.
    new: Option<Continuation>,
    note: String,
    plan: String,
}

/// The id of a discussion that continues `parent`: `<base>-n2`, then `-n3`
/// for the one after. A base too long for an id is cut and told apart by a
/// digest of the whole.
fn next_id(parent: &str, continued: bool, n: u32) -> String {
    let (base, first) = match parent.rsplit_once("-n") {
        Some((b, k)) if continued => match k.parse::<u32>() {
            Ok(k) => (b, k.saturating_add(1)),
            Err(_) => (parent, 2),
        },
        _ => (parent, 2),
    };
    let tail = format!("-n{}", first.saturating_add(n));
    if base.len() + tail.len() <= 48 {
        return format!("{base}{tail}");
    }
    let sum = &sha256_hex(base.as_bytes())[..8];
    let keep = 48 - tail.len() - sum.len() - 1;
    format!("{}-{sum}{tail}", &base[..keep.min(base.len())])
}

/// The ledger a continuation of `parent` is written to. Refused when `parent`
/// was already continued: the budget it left is that discussion's.
fn free_log(parent: &str, st: &State, env: &Env<'_>) -> Result<(String, DiscussionLog), String> {
    for n in 0..MAX_ID_TRIES {
        let id = next_id(parent, st.continues.is_some(), n);
        let log = DiscussionLog::at(env.dir, &id)?;
        let there = log.state()?;
        if there.contract.is_none() {
            return Ok((id, log));
        }
        if there.continues.is_some_and(|k| k.id == parent) {
            return Err(already(parent, &id));
        }
    }
    Err(format!(
        "no free id to continue `{parent}`: start a new discussion"
    ))
}

fn already(parent: &str, child: &str) -> String {
    format!(
        "discussion `{parent}` is closed and was already continued as `{child}`: add the note \
         there (`tole discuss resume {child} --note ...`)"
    )
}

fn plan_text(head: &str, note: &str, floor: u64, left: u64, budget: u64, rounds: u32) -> String {
    let fit = match left / floor.max(1) {
        0 => "not enough for one round at that floor".to_string(),
        k => format!("about {} round(s) at that floor", k.min(u64::from(rounds))),
    };
    format!(
        "{head}Note: {} characters (about {} tokens), sent with every later call and counted in \
         the estimate below.\n\
         Estimate: a round reserves at least {floor} tokens; {left} of this discussion's \
         budget of {budget} tokens are left, {fit}.\n\
         Budget: a hard cap: a call that does not fit stops the discussion with an escalation.",
        note.chars().count(),
        note.len() / 4,
    )
}

fn checked_driver(c: &Contract, log: DiscussionLog, env: &Env<'_>) -> Result<Driver, String> {
    let driver = Driver::from_config(
        env.cfg,
        env.paths,
        &c.participants,
        log,
        env.secrets.clone(),
        Arc::clone(&env.make),
        Arc::new(Budget::new(c.budget_tokens)),
    )?
    .with_workdir(env.workdir)
    .with_web(env.web.clone());
    web::need(c, env.web.as_ref())?;
    let driver = helper_tools::seat(driver, c, env.cfg, env.delegator.as_ref())?;
    driver.check_files(c)?;
    Ok(driver)
}

/// Checks everything a note on `id` needs and says what it would do. Writes
/// nothing and calls no provider.
fn planned(id: &str, note: &str, env: &Env<'_>) -> Result<Planned, String> {
    let note = clean_note(note, &env.secrets)?;
    let log = DiscussionLog::at(env.dir, id)?;
    let st = log.state()?;
    let c = st
        .contract
        .clone()
        .ok_or_else(|| format!("no discussion `{id}` in {}", env.dir.display()))?;
    let left = c.budget_tokens.saturating_sub(st.tokens_used);
    let open = match st.next() {
        Next::Contribute { round, .. }
        | Next::Summarize { round, .. }
        | Next::Check { round }
        | Next::Decide { round } => Some(round),
        Next::NeedContract | Next::Finish { .. } | Next::Done => None,
    };
    if matches!(st.next(), Next::Finish { .. }) {
        return Err(format!(
            "discussion `{id}` is finishing and its outcome is decided: close it with `tole \
             discuss resume {id}`, then add the note"
        ));
    }
    if let Some(round) = open {
        let new = st.takes_note(&note)?;
        let driver = checked_driver(&c, log, env)?;
        if new && round >= c.max_rounds && driver.already_asked(&st, round)? {
            // That voice did not read it, so the round cannot report, and
            // there is no other: tokens spent for a certain escalation.
            return Err(format!(
                "discussion `{id}` is in its last round ({round} of {}) and somebody has already \
                 spoken in it or is still working on it, so it cannot answer a note any more: let \
                 it end with `tole discuss resume {id}`, then add the note, which starts a new \
                 discussion with what the budget has left",
                c.max_rounds
            ));
        }
        let mut notes = st.notes.clone();
        if new {
            notes.push(OwnerNote {
                seq: 0,
                round,
                text: note.clone(),
            });
        }
        let background = driver.background(&c)?;
        let cx = Context {
            background: &background,
            notes: &notes,
            continues: st.continues.as_ref(),
        };
        let head = format!(
            "Discussion `{id}` goes on with your note{} in round {round} of at most {}.",
            if new { "" } else { " (already recorded)" },
            c.max_rounds
        );
        let rounds = c.max_rounds.saturating_sub(round) + 1;
        let searches = web::left(&c, &st);
        let floor = driver.floor(&c, round, &cx, &searches);
        let head = format!("{head}\n{}", web::note_lines(&c, c.web_searches, &searches));
        let plan = plan_text(&head, &note, floor, left, c.budget_tokens, rounds);
        return Ok(Planned {
            driver,
            id: id.to_string(),
            new: None,
            note,
            plan,
        });
    }
    let (new_id, new_log) = free_log(id, &st, env)?;
    if st.notes.len() >= MAX_OWNER_NOTES {
        return Err(format!(
            "discussion `{id}` is closed and already has {MAX_OWNER_NOTES} owner notes, the most \
             a chain of discussions carries: start a new one"
        ));
    }
    let outcome = st.closed.as_ref().map(|(g, _)| *g).ok_or("not closed")?;
    let mut contract = c.clone();
    contract.id = new_id.clone();
    contract.budget_tokens = left;
    // The searches the participant who searched most has left, for everyone:
    // the new ledger counts from zero, so nobody gets more than the owner gave.
    let used = c.participants.iter().map(|p| st.searches(p)).max();
    contract.web_searches = c.web_searches.saturating_sub(used.unwrap_or(0));
    let summary = match st.summaries.values().next_back() {
        // Stopped before its first round ended: what it was itself told.
        None => {
            let told = st.continues.as_ref().map(|k| k.summary.as_str());
            told.map(|s| sanitize(s, &env.secrets, usize::MAX).text)
        }
        last => Some(earlier_summary(last, &env.secrets)),
    };
    let continues = Continues {
        id: id.to_string(),
        outcome,
        summary: summary.unwrap_or_default(),
    };
    // Recorded under the secrets and rules of their day, sent under today's.
    let mut notes = Vec::with_capacity(st.notes.len() + 1);
    for (i, n) in st.notes.iter().enumerate() {
        notes.push(clean_note(&n.text, &env.secrets).map_err(|e| {
            format!(
                "owner note {} of discussion `{id}` cannot be carried over with today's \
                 redaction ({e}): start a new discussion",
                i + 1
            )
        })?);
    }
    notes.push(note.clone());
    let driver = checked_driver(&contract, new_log, env)?;
    let shown: Vec<OwnerNote> = notes
        .iter()
        .map(|t| OwnerNote {
            seq: 1,
            round: 1,
            text: t.clone(),
        })
        .collect();
    let background = driver.background(&contract)?;
    let cx = Context {
        background: &background,
        notes: &shown,
        continues: Some(&continues),
    };
    let searches = vec![contract.web_searches; contract.participants.len()];
    let floor = driver.floor(&contract, 1, &cx, &searches);
    if left < floor {
        // A closed discussion is continued once, so a continuation that could
        // not run a round would only use that up.
        return Err(format!(
            "discussion `{id}` is closed and its budget of {} tokens has {left} left, less than \
             the {floor} one round reserves: a note does not raise it, start a new discussion",
            c.budget_tokens
        ));
    }
    let head = format!(
        "Discussion `{id}` is closed and stays closed; your note starts `{new_id}`, which \
         continues it with the same question, criteria and participants, up to {} rounds.",
        contract.max_rounds
    );
    let head = format!(
        "{head}\n{}",
        web::note_lines(&contract, c.web_searches, &searches)
    );
    let plan = plan_text(&head, &note, floor, left, c.budget_tokens, c.max_rounds);
    Ok(Planned {
        driver,
        id: new_id,
        new: Some(Continuation {
            contract,
            continues,
            notes,
        }),
        note,
        plan,
    })
}

/// The dry run of [`resume`]: what the note would start and what it may cost,
/// the note counted. Writes nothing and calls no provider.
pub fn plan(id: &str, note: &str, env: &Env<'_>) -> Result<String, String> {
    planned(id, note, env).map(|p| format!("{}\n", p.plan))
}

/// Records the note, on `id` or as a new discussion, ready to run. Everything
/// that can be refused is refused before the one ledger write.
pub fn prepare(id: &str, note: &str, env: &Env<'_>) -> Result<Ready, String> {
    let p = planned(id, note, env)?;
    match p.new {
        None => {
            p.driver.note_from_owner(&p.note)?;
        }
        Some(n) => p
            .driver
            .start_continuation(n.contract, n.continues, n.notes)
            .map_err(|e| {
                // Another note won the new id between the look and the write.
                if e.contains("already has a contract") {
                    already(id, &p.id)
                } else {
                    e
                }
            })?,
    }
    Ok(Ready {
        driver: p.driver,
        id: p.id,
        plan: p.plan,
        advice: Vec::new(),
    })
}

/// Continues discussion `id` with an owner note and runs it to its end.
pub fn resume(id: &str, note: &str, env: &Env<'_>) -> Result<String, String> {
    let ready = prepare(id, note, env)?;
    let out = ready
        .driver
        .run()
        .map_err(|e| super::resumable(&ready.id, &env.secrets, &e))?;
    Ok(format!(
        "{}\n\n{}",
        ready.plan,
        table::finish_in(&out, &ready.id, env)
    ))
}

/// Whether a helper was started for `call`, though a crash kept its handle
/// out of the ledger.
fn started(st: &State, call: &str, runner: &dyn Independent) -> Result<bool, String> {
    let id = st.contract.as_ref().map_or("", |c| c.id.as_str());
    Ok(runner.find(&format!("{id}-{call}"))?.is_some())
}

impl Driver {
    /// Whether a note recorded now would go unheard in `round`: somebody
    /// spoke or was answered, or a helper is at work. A helper that was
    /// started is polled, not asked anew, so its turn is the old one.
    fn already_asked(&self, st: &State, round: u32) -> Result<bool, String> {
        if st.spoken_in(round) {
            return Ok(true);
        }
        for p in st.roster(round) {
            match st.open_call(round, &format!("participant-{p}")) {
                Some((_, Some(_))) => return Ok(true),
                Some((call, None)) => {
                    if let Some(runner) = self.independent.get(&p) {
                        if started(st, &call, runner.as_ref())? {
                            return Ok(true);
                        }
                    }
                }
                None => {}
            }
        }
        Ok(false)
    }

    /// Least tokens one round reserves with `cx`: every participant's turn,
    /// from the request it is sent, and the claim-checker's call. The digest
    /// of the round before is not known yet, hence the least. `left` are the
    /// web searches each participant has left ([`web::left`]).
    pub(super) fn floor(&self, c: &Contract, round: u32, cx: &Context<'_>, left: &[u32]) -> u64 {
        let turn = |(who, left): (&String, &u32)| {
            let req = self.voice_request(c, round, who, (None, None), cx);
            if self.independent.contains_key(who) {
                helper_tools::task(&req, &c.tools).1
            } else {
                host::estimate(&req, host::PARTICIPANT_REPLY_TOKENS) + web::offer_tokens(*left)
            }
        };
        c.participants.iter().zip(left).map(turn).sum::<u64>() + host::checker_floor(c, cx)
    }

    /// Records an owner note on this driver's open discussion (#1078).
    pub fn note_from_owner(&self, text: &str) -> Result<bool, String> {
        self.log.note(text, (self.now)())
    }

    /// The open helper call a resume goes on with. One that no helper was
    /// started for and that is older than the newest note is given back: the
    /// helper started now reads the note, and only a new call says so. A
    /// helper that was started has the old text and keeps its call.
    pub(super) fn usable(
        &self,
        st: &State,
        open: Option<(String, Option<String>)>,
        runner: &dyn Independent,
    ) -> Result<Option<(String, Option<String>)>, String> {
        let Some((call, None)) = &open else {
            return Ok(open);
        };
        if !st.before_note(call) || started(st, call, runner)? {
            return Ok(open);
        }
        self.log.settle_unsent(call, (self.now)())?;
        Ok(None)
    }

    /// Whether another process added an owner note after a request was built
    /// from a state with `held` notes: it is asked again, with the note.
    pub(super) fn note_came(&self, held: usize) -> Result<bool, String> {
        Ok(self.log.state()?.notes.len() != held)
    }

    /// The same for the reserved, unsent `call`, which is then given back. A
    /// note that lands after this look is newer than the call in the ledger,
    /// and [`State::note_unheard`] sees it.
    pub(super) fn overtaken(&self, call: &str, held: usize) -> Result<bool, String> {
        let came = self.note_came(held)?;
        if came {
            self.log.settle_unsent(call, (self.now)())?;
        }
        Ok(came)
    }
}
