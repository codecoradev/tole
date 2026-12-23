//! Remote approval escalation (issue #200): when a serve-face session
//! hits a Write approval, the pending decision becomes a queue entry; a
//! remote client (CLI, later uteke-mobile) lists/approves/denies.
//!
//! Semantics ride the EXISTING machinery — nothing new is invented:
//! - the queue approver denies the call (fail-closed, #84 semantics) →
//!   the turn settles as `ApprovalRequired`, resumable;
//! - an ALLOW decision stores a one-shot (tool + canonical input: the
//!   `call_fingerprint` key and the exact [`call_digest`], #1548) and triggers
//!   an approvals-only resume (`resume_turn`) — the replayed guarded intent
//!   re-consults the approver, the digest matches once, the tool executes;
//! - a DENY decision just records the verdict — the session stays
//!   settled exactly as an interactive denial;
//! - entries expire to denied ([`EXPIRY_SECS`], pruned lazily on every
//!   list/decide) so missions never hang silently;
//! - every decision lands a durable `fact/approval_*` register on the
//!   session (the audit trail) — written by the serve route, not here.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tole_core::action_summary::ActionSummary;
use tole_core::turn::call_fingerprint;

pub mod care;
mod queue_approver;
pub use queue_approver::QueueApprover;

/// Pending decisions expire to denied after this long (lazily pruned).
pub const EXPIRY_SECS: u64 = 900;

/// How long after an Allow its session stays protected from eviction while
/// the resume thread claims the turn.
const RESUME_GRACE_MS: u64 = 30_000;

/// One queued approval request.
#[derive(Clone, Debug)]
pub struct PendingApproval {
    pub id: String,
    pub session_id: String,
    pub tool: String,
    pub description: String,
    pub fingerprint: u64,
    /// The exact call ([`call_digest`], #1548): its Allow's one-shot is taken
    /// only by this digest. `None` for an entry queued by fingerprint alone.
    pub call_digest: Option<String>,
    pub created_at_ms: u64,
    pub status: ApprovalStatus,
    /// The session's durable file, recorded at queue time — the audit
    /// fallback for an evicted session must reopen the EXACT file
    /// (cora MAJOR #3: cwd-dependent layouts defeat daemon-cwd guesses).
    pub storage_path: std::path::PathBuf,
    /// Position in the queue's monotonic sequence (#571): lets a caller
    /// tell an entry queued during its own turn from an older one.
    pub seq: u64,
    /// The code-derived summary of the call (#1041), already redacted and
    /// bounded. `None` for an entry queued without one.
    pub summary: Option<ActionSummary>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Denied,
    Expired,
}

impl ApprovalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ApprovalStatus::Pending => "pending",
            ApprovalStatus::Approved => "approved",
            ApprovalStatus::Denied => "denied",
            ApprovalStatus::Expired => "expired",
        }
    }
}

/// The part of an approval an announcement needs: no storage path and no call
/// fingerprint. `Debug` leaves out the description too, because it is raw text
/// until a builder redacts it: a stray `{:?}` in a log must not print it.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ApprovalInfo {
    pub id: String,
    pub session_id: String,
    pub tool: String,
    /// The tool call's own text, NOT redacted: whoever builds an outgoing
    /// event must redact it first.
    pub description: String,
    pub created_at_ms: u64,
    /// The entry's place in the queue's sequence (monotonic).
    pub seq: u64,
}

impl std::fmt::Debug for ApprovalInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApprovalInfo")
            .field("id", &self.id)
            .field("session_id", &self.session_id)
            .field("tool", &self.tool)
            .field("seq", &self.seq)
            .finish_non_exhaustive()
    }
}

impl From<&PendingApproval> for ApprovalInfo {
    fn from(e: &PendingApproval) -> ApprovalInfo {
        ApprovalInfo {
            id: e.id.clone(),
            session_id: e.session_id.clone(),
            tool: e.tool.clone(),
            description: e.description.clone(),
            created_at_ms: e.created_at_ms,
            seq: e.seq,
        }
    }
}

/// What an [`ApprovalNotifier`] is told (#911): a request was queued, or an
/// entry left `Pending`.
///
/// **No ordering is promised.** `Resolved` can reach the notifier before
/// `Requested` of the same id: an entry is visible to the decision route a
/// moment before `queue_entry` calls back (the callback runs after the lock is
/// released, by design). A receiver keys its state by approval id, and
/// `resolved` wins whatever the arrival order; `seq` orders entries.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum ApprovalEvent {
    /// `queue_entry` added this entry (status `Pending`).
    Requested(ApprovalInfo),
    /// The entry left `Pending`: `status` is `Approved`, `Denied` or `Expired`.
    /// Told exactly once per entry, because an entry leaves `Pending` once.
    Resolved {
        info: ApprovalInfo,
        status: ApprovalStatus,
    },
}

/// Called after an event, with NO queue lock held, on the thread that caused
/// it (a turn queuing a request, the decision route, the expiry timer). It
/// must only enqueue, and must never block: not on a full bounded channel
/// (`try_send` or an unbounded push), not on a lock another thread holds while
/// it does I/O. An approval never waits for it and never fails because of it,
/// a panic in it is caught, but a stall delays the fail-closed `Deny` and the
/// operator's reply, and `catch_unwind` cannot help with that.
pub type ApprovalNotifier = Arc<dyn Fn(ApprovalEvent) + Send + Sync>;

#[derive(Default)]
pub struct ApprovalQueue {
    entries: Mutex<Vec<PendingApproval>>,
    /// Set by `tole serve` when a webhook destination lists approval events;
    /// absent, the paths below are unchanged.
    notifier: Mutex<Option<ApprovalNotifier>>,
    /// Count of entries ever queued; each entry carries its number.
    seq: std::sync::atomic::AtomicU64,
    /// Approved one-shots keyed by (SESSION, fingerprint) — a shared
    /// tool+input across sessions must never let one session's ALLOW
    /// authorize another's replay (cora MAJOR). Value: tool, granted time
    /// for the stale sweep, and the exact call digest a take must match.
    one_shot: Mutex<HashMap<(String, u64), (String, u64, Option<String>)>>,
}

/// The exact identity of a call (#1548): SHA-256 of the tool name and its
/// canonical (sorted-keys) input. The 64-bit `call_fingerprint` keys the
/// one-shot; this is compared in full before the one-shot is spent, so two
/// calls whose fingerprints collide never consume each other's grant.
pub fn call_digest(tool: &str, input: &Value) -> String {
    let canonical = tole_core::plugin_lock::canonical_json(input);
    tole_core::discussion::sha256_hex(format!("{tool}\0{canonical}").as_bytes())
}

#[derive(Debug)]
pub enum DecisionOutcome {
    #[non_exhaustive]
    Decided {
        status: ApprovalStatus,
        session_id: String,
        tool: String,
        /// This call moved the entry out of `Pending`. False for a repeat
        /// (the stored status is returned) and for an entry that had already
        /// expired, so only the first decision is ever announced.
        transitioned: bool,
    },
    Unknown,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl ApprovalQueue {
    pub fn shared() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Installs (or removes) the notifier (#911). Replaces any earlier one.
    pub fn set_notifier(&self, notifier: Option<ApprovalNotifier>) {
        *self.notifier.lock().unwrap_or_else(|p| p.into_inner()) = notifier;
    }

    /// Tells the notifier, if there is one; `event` is only built then. The
    /// caller holds no queue lock: the Arc is copied out of its mutex first,
    /// and a panic in the notifier is caught, so an approval is never changed
    /// or failed by it (a stall is the notifier's contract, see
    /// [`ApprovalNotifier`]).
    fn notify(&self, event: impl FnOnce() -> ApprovalEvent) {
        let n = self
            .notifier
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(n) = n {
            let event = event();
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| n(event)));
        }
    }

    /// Moves entries past their expiry out of `Pending` now (and tells the
    /// notifier), instead of waiting for the next lazy call. An idle serve
    /// calls it on a timer, so an unanswered approval still announces its
    /// expiry. Returns how many it expired.
    pub fn expire_due(&self) -> usize {
        self.prune_expired().len()
    }

    /// Prune expired entries (pending → expired) and stale one-shots. Returns a
    /// full copy of each entry it expired, taken BEFORE the terminal entries
    /// are dropped below (the same call can both expire an entry and drop it),
    /// and tells the notifier of each after every lock is released.
    fn prune_expired(&self) -> Vec<PendingApproval> {
        let now = now_ms();
        let mut expired = Vec::new();
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        for e in entries.iter_mut() {
            if e.status == ApprovalStatus::Pending
                && now.saturating_sub(e.created_at_ms) > EXPIRY_SECS * 1000
            {
                e.status = ApprovalStatus::Expired;
                expired.push(e.clone());
            }
        }
        // Bounding (cora MAJOR): terminal entries past the visibility
        // budget leave the Vec entirely — a long-running daemon must not
        // grow unbounded, and every GET /approvals must stay small.
        entries.retain(|e| {
            !(e.status != ApprovalStatus::Pending
                && now.saturating_sub(e.created_at_ms) > EXPIRY_SECS * 1000)
        });
        drop(entries);
        // Stale one-shots (a resumed turn that never replayed) die with
        // the same budget — no forever-granted authorization.
        self.one_shot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|_, (_, granted, _)| now.saturating_sub(*granted) <= EXPIRY_SECS * 1000);
        for entry in &expired {
            self.notify(|| ApprovalEvent::Resolved {
                info: entry.into(),
                status: ApprovalStatus::Expired,
            });
        }
        expired
    }

    /// Register a pending decision for a denied Write call. Returns the
    /// entry id.
    pub fn queue_entry(
        &self,
        session_id: &str,
        tool: &str,
        description: &str,
        fingerprint: u64,
        storage_path: std::path::PathBuf,
    ) -> String {
        self.queue_entry_with_summary(
            session_id,
            tool,
            description,
            fingerprint,
            storage_path,
            None,
        )
    }

    /// [`Self::queue_entry`] with the call's summary (#1041).
    pub fn queue_entry_with_summary(
        &self,
        session_id: &str,
        tool: &str,
        description: &str,
        fingerprint: u64,
        storage_path: std::path::PathBuf,
        summary: Option<ActionSummary>,
    ) -> String {
        let call = (fingerprint, None);
        self.push_entry(session_id, tool, description, call, storage_path, summary)
    }

    /// Queue a denied call with its fingerprint and exact digest (#1548), so
    /// the one-shot of its Allow is spent only by this very call.
    pub fn queue_call(
        &self,
        session_id: &str,
        req: &tole_core::approval::ToolRequest<'_>,
        call: (u64, String),
        storage_path: std::path::PathBuf,
    ) -> String {
        let (tool, summary) = (req.tool, Some(req.action_summary()));
        let call = (call.0, Some(call.1));
        self.push_entry(
            session_id,
            tool,
            &req.description,
            call,
            storage_path,
            summary,
        )
    }

    fn push_entry(
        &self,
        session_id: &str,
        tool: &str,
        description: &str,
        (fingerprint, call_digest): (u64, Option<String>),
        storage_path: std::path::PathBuf,
        summary: Option<ActionSummary>,
    ) -> String {
        self.prune_expired();
        // Issue #255 (rescan #36): the id previously used only
        // (millisecond timestamp, low-32 fingerprint) — two entries
        // queued in the same millisecond with matching fingerprints
        // collided. Cora CI round: a bare process-local counter still
        // collides ACROSS processes (each CLI is one process per
        // session, both emitting seq 0) and after restart. Mix in a
        // per-process RANDOM NONCE (generated once per process) so ids
        // are unique across processes and restarts.
        static NONCE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        let nonce = *NONCE.get_or_init(|| {
            let mut b = [0u8; 8];
            if std::fs::File::open("/dev/urandom")
                .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b))
                .is_err()
            {
                // Fallback: time + pid hash (still cross-process unique
                // in practice).
                let t = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0);
                b = (t ^ (std::process::id() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                    .to_le_bytes();
            }
            u64::from_le_bytes(b)
        });
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let id = format!("apr-{:x}-{:x}{:x}", now_ms(), nonce, seq);
        // The sequence number is taken under the entries lock, so sequence
        // order is insertion order and `mark()` (which locks too) never
        // sees a number whose entry is not in the Vec yet.
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let entry_seq = self.seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let entry = PendingApproval {
            id: id.clone(),
            session_id: session_id.to_string(),
            tool: tool.to_string(),
            description: description.to_string(),
            fingerprint,
            call_digest,
            created_at_ms: now_ms(),
            status: ApprovalStatus::Pending,
            storage_path,
            seq: entry_seq,
            summary,
        };
        entries.push(entry.clone());
        drop(entries);
        self.notify(|| ApprovalEvent::Requested((&entry).into()));
        id
    }

    /// The recorded durable file of a session's latest queued entry
    /// (audit fallback for evicted sessions).
    pub fn storage_path(&self, session_id: &str) -> Option<std::path::PathBuf> {
        self.prune_expired();
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .rev()
            .find(|e| e.session_id == session_id)
            .map(|e| e.storage_path.clone())
    }

    /// True when `session_id` must stay live in memory: it has a Pending
    /// entry, or an Allow granted its one-shot less than [`RESUME_GRACE_MS`]
    /// ago that the resume has not consumed yet. The second case closes the
    /// gap between the decision and the resume thread claiming the turn (the
    /// session is idle and no longer Pending there).
    pub fn has_pending(&self, session_id: &str) -> bool {
        self.prune_expired();
        let pending = self
            .entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .any(|e| e.session_id == session_id && e.status == ApprovalStatus::Pending);
        pending || {
            let now = now_ms();
            self.one_shot
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .any(|((sid, _), (_, granted, _))| {
                    sid == session_id && now.saturating_sub(*granted) < RESUME_GRACE_MS
                })
        }
    }

    /// Withdraw the one-shot an Allow of approval `id` granted, for a decision
    /// that turned out to resume nothing: a session reopened later must not
    /// silently consume it.
    pub fn revoke_one_shot(&self, id: &str) {
        let key = self
            .entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|e| e.id == id)
            .map(|e| (e.session_id.clone(), e.fingerprint));
        if let Some(key) = key {
            self.one_shot
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(&key);
        }
    }

    /// Validate an id WITHOUT mutating: (session_id, tool) when the
    /// entry is Pending. The decision route audits BEFORE deciding, so
    /// a failed audit leaves the queue untouched.
    pub fn peek_pending(&self, id: &str) -> Option<(String, String)> {
        self.prune_expired();
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|e| e.id == id && e.status == ApprovalStatus::Pending)
            .map(|e| (e.session_id.clone(), e.tool.clone()))
    }

    /// The queue position now (#571): snapshot it before a turn, then ask
    /// [`Self::queued_since`] what that turn queued.
    pub fn mark(&self) -> u64 {
        let _entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        self.seq.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The newest entry of `session_id` for `tool` queued strictly after
    /// `mark`, in any status (#571). The session id is part of the key, so
    /// another session's approval is never returned; the mark excludes
    /// older entries of the same session and tool, so a stop that queued
    /// nothing (a pre-tool hook denial) never picks up a stale row.
    pub fn queued_since(&self, session_id: &str, tool: &str, mark: u64) -> Option<PendingApproval> {
        self.prune_expired();
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .rev()
            .find(|e| e.session_id == session_id && e.tool == tool && e.seq > mark)
            .cloned()
    }

    /// Apply an operator decision.
    pub fn decide(&self, id: &str, allow: bool) -> DecisionOutcome {
        self.prune_expired();
        let (outcome, resolved) = {
            let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            let Some(e) = entries.iter_mut().find(|e| e.id == id) else {
                return DecisionOutcome::Unknown;
            };
            if e.status != ApprovalStatus::Pending {
                return DecisionOutcome::Decided {
                    status: e.status,
                    session_id: e.session_id.clone(),
                    tool: e.tool.clone(),
                    transitioned: false,
                };
            }
            if allow {
                e.status = ApprovalStatus::Approved;
                self.one_shot
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .insert(
                        (e.session_id.clone(), e.fingerprint),
                        (e.tool.clone(), now_ms(), e.call_digest.clone()),
                    );
            } else {
                e.status = ApprovalStatus::Denied;
            }
            (
                DecisionOutcome::Decided {
                    status: e.status,
                    session_id: e.session_id.clone(),
                    tool: e.tool.clone(),
                    transitioned: true,
                },
                e.clone(),
            )
        };
        // The entries lock is released: only the first decision is announced.
        self.notify(|| ApprovalEvent::Resolved {
            info: (&resolved).into(),
            status: resolved.status,
        });
        outcome
    }

    /// List pending-or-recently-decided entries, optionally filtered by
    /// session. Expired entries are marked (lazily) before listing.
    pub fn list(&self, session: Option<&str>) -> Vec<PendingApproval> {
        self.prune_expired();
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .filter(|e| session.map(|s| e.session_id == s).unwrap_or(true))
            .cloned()
            .collect()
    }

    /// Consume a one-shot approval for a replayed call (exactly once,
    /// and only for the SAME session that queued it), only when `digest`
    /// equals the approved call's own (#1548); a mismatch leaves it.
    pub(crate) fn take_one_shot(&self, session_id: &str, fp: u64, digest: Option<&str>) -> bool {
        let mut one_shot = self.one_shot.lock().unwrap_or_else(|p| p.into_inner());
        let key = (session_id.to_string(), fp);
        let exact = one_shot.get(&key).is_some_and(|g| g.2.as_deref() == digest);
        exact && one_shot.remove(&key).is_some()
    }
}

/// JSON view for the REST list.
/// `description` redacted with what serve redacts every egress with: the
/// process set (environment names and the role secrets of webhook keys and the
/// serve token) plus the `${NAME}` secrets of `web_fetch` headers, which are
/// only in the set once a session was built.
pub fn redact_description(description: &str) -> String {
    egress_secrets().redact(description).into_owned()
}

pub fn egress_secrets() -> tole_core::secrets::SecretSet {
    let mut set = tole_core::secrets::process_secrets();
    for (name, value) in tole_core::web::header_secrets(&|k| std::env::var(k).ok()) {
        set = set.with(&name, &value);
    }
    set
}

pub fn approval_json(e: &PendingApproval) -> Value {
    // The description is a tool call's own text (a path, a command, input), so
    // it can carry a secret the model read. `GET /approvals` and the event
    // stream are the one place it left the process unredacted (#911, design
    // section 6, question 11): redact it with the process's secret set.
    let set = egress_secrets();
    let description = set.redact(&e.description).into_owned();
    let mut row = json!({
        "id": e.id,
        "sessionId": e.session_id,
        "tool": e.tool,
        "description": description,
        "status": e.status.as_str(),
        "createdAtMs": e.created_at_ms,
        "expiresInSeconds": EXPIRY_SECS,
    });
    // #1041: the shared, code-derived summary, redacted once more with the
    // egress set (header secrets are only known here). Absent for an entry
    // queued without one, so an old consumer's row is unchanged.
    if let Some(s) = &e.summary {
        row["summary"] = json!(s.finalized(&set));
    }
    row
}

/// The `POST /sessions/{id}/prompt` body for a turn that stopped on an
/// approval (#571), or `None` when the stop queued nothing. `mark` is
/// [`ApprovalQueue::mark`] taken before the turn: only an entry of this
/// session and `tool` queued DURING the turn counts, so a pre-tool hook
/// denial (the turn reports the same outcome but nothing waits for a
/// decision) is `None`, as is an older undecided entry. The body is
/// `stopReason: "approval_required"` plus the queue row (the
/// `GET /approvals` shape) while that entry is still pending; when it
/// expired or was decided in the meantime `approval` is omitted.
pub fn approval_required_body(
    queue: &ApprovalQueue,
    session_id: &str,
    tool: &str,
    mark: u64,
) -> Option<Value> {
    let e = queue.queued_since(session_id, tool, mark)?;
    let mut out = json!({"stopReason": "approval_required"});
    if e.status == ApprovalStatus::Pending {
        out["approval"] = approval_json(&e);
    }
    Some(out)
}

/// Thin std-only HTTP helper for the CLI consumer (tole serve speaks
/// one-request-per-connection `Connection: close` — a raw TcpStream is
/// the dependency-free client).
fn http_call(
    url: &str,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> anyhow::Result<(u16, Value)> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream;
    // Issue #246 (rescan #35): the raw-TcpStream transport is plaintext
    // by design (loopback approval daemon, Connection: close). An
    // https:// URL can NEVER be served correctly over it — stripping
    // the scheme silently sent the Bearer token in cleartext. Loud
    // refusal; no downgrade.
    if url.starts_with("https://") {
        return Err(anyhow::anyhow!(
            "approval endpoint {url} uses https:// but the approval HTTP client is a plaintext \
             loopback-only transport — serve the approval daemon over http:// (the bearer token \
             would otherwise cross the wire unencrypted)"
        ));
    }
    // url → host:port (+ optional base path is not supported; the serve
    // face is root-mounted).
    let authority = url
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();
    let mut stream =
        TcpStream::connect(&authority).map_err(|e| anyhow::anyhow!("connect {authority}: {e}"))?;
    let req = match body {
        Some(b) => format!(
            "{method} {path} HTTP/1.1\r\nHost: {authority}\r\n\
             Authorization: Bearer {token}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{b}",
            b.len()
        ),
        None => format!(
            "{method} {path} HTTP/1.1\r\nHost: {authority}\r\n\
             Authorization: Bearer {token}\r\nConnection: close\r\n\r\n"
        ),
    };
    stream
        .write_all(req.as_bytes())
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    let mut payload = String::new();
    loop {
        let mut line = String::new();
        if reader
            .read_line(&mut line)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            == 0
        {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            reader
                .read_to_string(&mut payload)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            break;
        }
    }
    let v = serde_json::from_str(payload.trim()).unwrap_or(Value::Null);
    Ok((code, v))
}

/// CLI entry: `tole approvals list|allow|deny`.
pub fn cli(action: &str, id: Option<&str>, url: &str, token: &str) -> anyhow::Result<()> {
    match action {
        "list" => {
            let (code, v) = http_call(url, token, "GET", "/approvals", None)?;
            if code != 200 {
                anyhow::bail!("serve returned {code}: {v}");
            }
            println!("{}", serde_json::to_string_pretty(&v)?);
            Ok(())
        }
        allow_or_deny @ ("allow" | "deny") => {
            let Some(id) = id else {
                anyhow::bail!("`tole approvals {allow_or_deny}` needs an <id>");
            };
            let body = json!({"decision": allow_or_deny}).to_string();
            let (code, v) = http_call(
                url,
                token,
                "POST",
                &format!("/approvals/{id}/decision"),
                Some(&body),
            )?;
            if !(200..300).contains(&code) {
                anyhow::bail!("serve returned {code}: {v}");
            }
            println!("{}", serde_json::to_string_pretty(&v)?);
            Ok(())
        }
        other => anyhow::bail!("unknown action {other:?} — use list | allow | deny"),
    }
}

#[cfg(test)]
#[path = "../tests/unit/approvals_notify_tests.rs"]
mod notify_tests;
#[cfg(test)]
#[path = "../tests/unit/approvals_tests.rs"]
mod tests;
