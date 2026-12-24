//! Approval events (#911, design sections 4 and 8): a bounded, in-memory queue
//! and the notifier that fills it.
//!
//! Approval events are **volatile**: `ApprovalQueue` itself is in memory and
//! empty after a restart, so replaying `approval_requested` would announce
//! something that can no longer be decided. A gateway reconciles with
//! `GET /approvals` when it starts. The queue holds at most 256 events per
//! destination; a new one is dropped (and counted) when it is full, except that
//! a full queue makes room for a `turn_finished` by replacing the oldest queued
//! one of the same session (#962, provisional D8: `turn::OVERFLOW_REPLACES_OLDEST_PER_SESSION`).
//!
//! `turn_finished` (#962, provisional D1) rides the same volatile queue with its
//! own, longer retry horizon (`turn`): the session and its answer are durable,
//! so a receiver that misses an event reconciles through the authenticated
//! session routes.
//!
//! Nothing here does I/O. [`notifier`] returns the callback the approval queue
//! calls, after its own locks are released, on the thread that caused the
//! event: a turn queuing a request, the decision route, the expiry timer. It
//! only builds the (redacted) body and pushes it, holding this queue's mutex
//! for the push alone, so an approval is never delayed by a slow receiver.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tole_core::secrets::SecretSet;

use crate::approvals::{ApprovalEvent, ApprovalNotifier, ApprovalStatus};

use super::event::{self, ApprovalOutcome, ApprovalRequest, Resolution};
use super::turn::{self, TurnNotifier, TurnSignal};
use super::{Destinations, Event};

/// Events held per destination.
pub const MAX_PER_DESTINATION: usize = 256;
/// How long an approval event stays worth sending: an approval lives 900 s, and
/// a stale `approval_requested` is worse than none.
pub const LIFETIME_SECS: i64 = crate::approvals::EXPIRY_SECS as i64;

/// One event waiting to be sent.
#[derive(Clone, PartialEq, Eq)]
pub struct Queued {
    pub dest: String,
    pub id: String,
    pub event: Event,
    /// The exact body that is signed and sent, redacted when it was built.
    pub body: String,
    /// Not sent after this time (unix seconds).
    pub deadline: i64,
    /// Attempt results so far.
    pub attempts: u32,
    /// Not before this time.
    pub next_at: i64,
    /// The session a `turn_finished` is about (`None` for every other event):
    /// the key of the overflow rule.
    pub session: Option<String>,
}

// The body is redacted but private: `Debug` shows the shape only.
impl std::fmt::Debug for Queued {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Queued")
            .field("dest", &self.dest)
            .field("id", &self.id)
            .field("event", &self.event)
            .field("attempts", &self.attempts)
            .finish_non_exhaustive()
    }
}

/// Why an event was not queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// 256 events are already waiting for this destination.
    Full,
}

/// The bounded queue. One consumer per destination (that destination's sender
/// worker, #980) and any number of producers.
#[derive(Default)]
pub struct VolatileQueue {
    by_dest: Mutex<BTreeMap<String, VecDeque<Queued>>>,
    dropped: AtomicU64,
}

impl VolatileQueue {
    pub fn new() -> Arc<VolatileQueue> {
        Arc::new(VolatileQueue::default())
    }

    /// Appends `event`, unless 256 are waiting for its destination (then it is
    /// dropped and counted). The mutex is held for the push only.
    pub fn push(&self, event: Queued) -> Result<(), Refused> {
        let mut m = self.by_dest.lock().unwrap_or_else(|p| p.into_inner());
        let q = m.entry(event.dest.clone()).or_default();
        if q.len() >= MAX_PER_DESTINATION {
            // A turn end replaces an older one of its session instead of being
            // lost: only the latest settle of a session matters to a receiver.
            if turn::OVERFLOW_REPLACES_OLDEST_PER_SESSION
                && event.event == Event::TurnFinished
                && replace_oldest_of_session(q, event.session.as_deref())
            {
                q.push_back(event);
                drop(m);
                self.dropped.fetch_add(1, Ordering::Relaxed);
                return Ok(());
            }
            drop(m);
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return Err(Refused::Full);
        }
        q.push_back(event);
        Ok(())
    }

    /// New events dropped (or replaced) because a destination's queue was
    /// full, since start. A refused retry is not counted here.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Events waiting for `dest`.
    pub fn len(&self, dest: &str) -> usize {
        self.by_dest
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(dest)
            .map_or(0, VecDeque::len)
    }

    pub fn is_empty(&self) -> bool {
        self.by_dest
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .all(VecDeque::is_empty)
    }

    /// Removes and returns, for each destination, the oldest event that is due
    /// at `now` (its retry time has come). FIFO per destination, but an event
    /// that is waiting for a retry does not hold back the ones behind it, so one
    /// poisoned event cannot stall a destination. Events past their deadline are
    /// removed too and returned in `expired`: they are never sent.
    pub fn take_due(&self, now: i64) -> Taken {
        self.take_due_where(now, &|_| true)
    }

    /// [`Self::take_due`] for the destinations `wanted` accepts only; the queues
    /// of the others are left untouched (#980: one worker per destination takes
    /// its own events only).
    pub fn take_due_where(&self, now: i64, wanted: &dyn Fn(&str) -> bool) -> Taken {
        let mut m = self.by_dest.lock().unwrap_or_else(|p| p.into_inner());
        let mut out = Taken::default();
        for (dest, q) in m.iter_mut() {
            if !wanted(dest) {
                continue;
            }
            let mut i = 0;
            while i < q.len() {
                if q[i].deadline <= now {
                    out.expired.extend(q.remove(i));
                } else {
                    i += 1;
                }
            }
            if let Some(pos) = q.iter().position(|e| e.next_at <= now) {
                out.due.extend(q.remove(pos));
            }
        }
        m.retain(|_, q| !q.is_empty());
        out
    }

    /// Puts an event back (a retry). It goes to the back; only its own
    /// `next_at` holds it, and it still counts against the bound. A retry is
    /// older than anything queued for its session after it was taken, so it
    /// never takes the D8 overflow replacement: when the queue is full the
    /// retry is the one dropped, never a newer event. It is not added to
    /// [`Self::dropped`]: the sender gives it up and reports it itself
    /// (`queue_full`), so it is reported once.
    pub fn requeue(&self, event: Queued) -> Result<(), Refused> {
        let mut m = self.by_dest.lock().unwrap_or_else(|p| p.into_inner());
        let q = m.entry(event.dest.clone()).or_default();
        if q.len() >= MAX_PER_DESTINATION {
            return Err(Refused::Full);
        }
        q.push_back(event);
        Ok(())
    }
}

/// Removes the oldest queued `turn_finished` of `session`; failing that, the
/// oldest of any session that has two queued (its newer one still stands). True
/// when a slot was freed.
fn replace_oldest_of_session(q: &mut VecDeque<Queued>, session: Option<&str>) -> bool {
    fn turn_of(e: &Queued) -> Option<Option<&str>> {
        (e.event == Event::TurnFinished).then_some(e.session.as_deref())
    }
    if let Some(pos) = session.and_then(|s| q.iter().position(|e| turn_of(e) == Some(Some(s)))) {
        q.remove(pos);
        return true;
    }
    let mut seen = std::collections::BTreeSet::new();
    let newer_exists: Vec<bool> = q
        .iter()
        .rev()
        .map(|e| match turn_of(e) {
            Some(s) => !seen.insert(s),
            None => false,
        })
        .collect();
    // `newer_exists` is in reverse order: index i here is q[len - 1 - i].
    let pos = newer_exists
        .iter()
        .rposition(|&dup| dup)
        .map(|i| q.len() - 1 - i);
    match pos {
        Some(p) => {
            q.remove(p);
            true
        }
        None => false,
    }
}

/// What [`VolatileQueue::take_due`] removed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// One due event per destination asked for, to be sent now.
    pub due: Vec<Queued>,
    /// Events whose deadline passed before they could be sent.
    pub expired: Vec<Queued>,
}

fn resolution(status: ApprovalStatus) -> Option<Resolution> {
    match status {
        ApprovalStatus::Approved => Some(Resolution::Approved),
        ApprovalStatus::Denied => Some(Resolution::Denied),
        ApprovalStatus::Expired => Some(Resolution::Expired),
        ApprovalStatus::Pending => None,
    }
}

/// Builds the body of `event` for each destination that lists its type, with
/// every text field redacted by `redact`, and returns what to queue. A
/// destination that does not list the type gets nothing, and neither does an
/// approval whose id is not a valid delivery id.
pub fn build(
    dests: &Destinations,
    event: &ApprovalEvent,
    now: i64,
    redact: &dyn Fn(&str) -> String,
) -> Vec<Queued> {
    let kind = match event {
        ApprovalEvent::Requested(_) => Event::ApprovalRequested,
        ApprovalEvent::Resolved { .. } => Event::ApprovalResolved,
        // A new variant is not announced until it is handled here.
        #[allow(unreachable_patterns)]
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for name in dests.names() {
        let Some(d) = dests.get(name) else { continue };
        if !d.events.contains(&kind) {
            continue;
        }
        let built = match event {
            ApprovalEvent::Requested(i) => event::approval_requested(
                name,
                now,
                &ApprovalRequest {
                    approval_id: &i.id,
                    session_id: &i.session_id,
                    tool: &i.tool,
                    description: &i.description,
                    created_at: (i.created_at_ms / 1000) as i64,
                    expires_at: (i.created_at_ms / 1000) as i64 + LIFETIME_SECS,
                    auto_at: i.auto_at_ms.map(|ms| (ms / 1000) as i64),
                },
                redact,
            ),
            ApprovalEvent::Resolved { info, status } => {
                let Some(r) = resolution(*status) else {
                    continue;
                };
                event::approval_resolved(
                    name,
                    now,
                    &ApprovalOutcome {
                        approval_id: &info.id,
                        session_id: &info.session_id,
                        tool: &info.tool,
                        resolution: r,
                        resolved_at: now,
                        source: info.decided_by.map(|d| d.as_str()),
                    },
                    redact,
                )
            }
            #[allow(unreachable_patterns)]
            _ => continue,
        };
        let Ok(built) = built else { continue };
        let Ok(body) = String::from_utf8(built.body) else {
            continue;
        };
        out.push(Queued {
            dest: name.to_string(),
            id: built.id,
            event: kind,
            body,
            // A request is worth sending until it would have expired; a
            // resolution for as long as an approval lives.
            deadline: match event {
                ApprovalEvent::Requested(i) => (i.created_at_ms / 1000) as i64 + LIFETIME_SECS,
                _ => now + LIFETIME_SECS,
            },
            attempts: 0,
            next_at: 0,
            session: None,
        });
    }
    out
}

/// Why a `turn_finished` was not queued for a destination, as a closed code for
/// the one stderr line (never a message).
pub const BAD_ID: &str = "bad_id";

/// Builds the `turn_finished` event for each destination that lists it. A
/// destination that does not list it gets nothing. `refused` is called with the
/// destination NAME and a closed code for an event that could not be built.
pub fn build_turn(
    dests: &Destinations,
    signal: &TurnSignal,
    now: i64,
    redact: &dyn Fn(&str) -> String,
    refused: &mut dyn FnMut(&str, &str),
) -> Vec<Queued> {
    let (end, approval_id) = signal.end.with_approval(signal.approval_id.clone());
    let mut out = Vec::new();
    for name in dests.names() {
        let Some(d) = dests.get(name) else { continue };
        if !d.events.contains(&Event::TurnFinished) {
            continue;
        }
        let built = match event::turn_finished(
            name,
            now,
            &signal.session_id,
            &end,
            approval_id.as_deref(),
            redact,
        ) {
            Ok(b) => b,
            Err(_) => {
                refused(name, BAD_ID);
                continue;
            }
        };
        let Ok(body) = String::from_utf8(built.body) else {
            continue;
        };
        out.push(Queued {
            dest: name.to_string(),
            id: built.id,
            event: Event::TurnFinished,
            body,
            deadline: now.saturating_add(turn::RETRY_HORIZON_SECS),
            attempts: 0,
            next_at: 0,
            session: Some(signal.session_id.clone()),
        });
    }
    out
}

/// The callback `tole serve` calls once per settled turn (#962): builds the
/// event for the destinations that list it and pushes it onto `queue`. No I/O;
/// it holds the queue's mutex for the push alone, so a turn is never delayed by
/// a slow receiver, and a full queue never changes its outcome. A refusal is one
/// stderr line with the destination NAME and a closed code.
pub fn turn_notifier(
    dests: Arc<Destinations>,
    queue: Arc<VolatileQueue>,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    secrets: Arc<dyn Fn() -> SecretSet + Send + Sync>,
) -> TurnNotifier {
    Arc::new(move |signal| {
        let set = secrets();
        let redact = |s: &str| set.redact(s).into_owned();
        let mut refused = |dest: &str, code: &str| {
            eprintln!("tole serve: webhook turn_finished event for `{dest}` not sent: {code}");
        };
        for q in build_turn(&dests, &signal, clock(), &redact, &mut refused) {
            let dest = q.dest.clone();
            if queue.push(q).is_err() {
                eprintln!(
                    "tole serve: webhook turn_finished event for `{dest}` not sent: queue_full"
                );
            }
        }
    })
}

/// The callback to install with `ApprovalQueue::set_notifier`: builds the events
/// for the destinations that list them and pushes them onto `queue`. `clock`
/// and `secrets` are read per event (the secret set grows as role secrets are
/// registered). It does no I/O and never blocks beyond the queue's own mutex.
pub fn notifier(
    dests: Arc<Destinations>,
    queue: Arc<VolatileQueue>,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    secrets: Arc<dyn Fn() -> SecretSet + Send + Sync>,
) -> ApprovalNotifier {
    Arc::new(move |event| {
        let set = secrets();
        let redact = |s: &str| set.redact(s).into_owned();
        for q in build(&dests, &event, clock(), &redact) {
            // A full queue drops the new event and counts it.
            let _ = queue.push(q);
        }
    })
}

#[cfg(test)]
#[path = "../../tests/unit/webhook_volatile_tests.rs"]
mod tests;
