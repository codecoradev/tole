//! The delegate tool (#585 part a, design `profiles-collaboration-secrets.md`
//! A6, A8): the host side of `tole_core::delegation`.
//!
//! `delegate` carves a child out of this session's node and starts it as a
//! budgeted `tole mission` (its steps, minutes and tokens are the carve),
//! optionally as a profile. Every cap is checked by the delegation tree
//! before anything spawns:
//! - **Depth:** the tool is registered only where `may_delegate` holds, and
//!   a child carries its log and node id in its environment
//!   (`child_env::DELEGATION_*`), so it can delegate again only while above
//!   the goal's `max_depth`.
//! - **Authority:** the child's `--allow` is parent ∩ profile (or the
//!   requested patterns a parent pattern covers). A delegated child takes
//!   allow and trust from its flags only (`config_apply`), never from its
//!   profile, config or environment.
//! - **Secrets:** the child keeps its provider keys plus the parent grant
//!   (∩ the profile's grants, with a profile); every other secret-named
//!   variable is scrubbed. The parent grant is the secret-named variables
//!   this process holds that its `[secrets]` release binds to some tool
//!   (#598), so a child never gains a secret its parent may not use.
//! - **Writers:** an `execute` child takes a write lease on the
//!   CANONICALIZED directory it works in (the worktree, else the workspace),
//!   checked before it spawns.
//! - **Usage:** a settled child is charged what its session usage records
//!   say; when they cannot be read, its whole carve.
//! - **Machine guard:** past `max_live_processes`, or while the machine
//!   resource guard ([`crate::machine_guard`]) says wait, a spawn is recorded
//!   `queued` and started by a later delegate or poll, from the recorded
//!   node, strictly in log order. Children start at `child_nice`.
//! - **Location:** the log and its queue live in the tole data dir
//!   ([`log_path`]), outside every workspace; children get its absolute path.
//!
//! `agent_start` / `agent_poll` stay for one release as aliases of
//! `delegate` / `delegate_poll`.
//!
//! A child that ended is settled by the PARENT ([`settle_finished`]): its
//! measured usage (its whole carve when unreadable) and the completion report
//! it handed in with `delegate_report`, read from its plain agent dir with
//! the caps of `tole_core::delegation_report`. `done` needs a complete
//! report; otherwise `incomplete` with the reasons.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tole_core::agents::AgentPollTool;
use tole_core::delegation::{
    Budget, BudgetRequest, DelegateRequest, Delegation, Goal, Mode, Node, Outcome, Spend,
    DEFAULT_MAX_DEPTH, DEFAULT_MAX_LIVE_PROCESSES,
};
use tole_core::tool::Tool;

use crate::config::Config;
use crate::ledger_file::{lease_alive, lease_of, FileStore};
use crate::machine_guard::{Guard, SharedProbe};
use tole_core::resource_guard::Thresholds;

/// The profile of a discussion's node in the delegation tree. Not a valid
/// profile name, so `delegate` can never record it.
pub const DISCUSSION_PROFILE: &str = "(discussion)";

/// The task of discussion `id`'s node.
pub fn discussion_task(id: &str) -> String {
    format!("discussion {id}")
}

/// The first characters of the task of an independent discussion
/// participant's child (#704). A `consult` child whose task starts with it is
/// launched as a participant: plan mode (no Write tool exists), no allow
/// patterns, and the participant marker in its environment. Only
/// restrictions hang on it, so a model that writes it into a `delegate` task
/// only makes its own child stricter.
pub const PARTICIPANT_MARKER: &str = "[tole discussion call ";

/// The delegation log, next to the agent dirs of the root session.
pub const LOG_FILE: &str = "delegation.jsonl";
/// Defaults of a goal's budget when `[delegation]` sets none.
pub const DEFAULT_GOAL_BUDGET: u64 = 1_000_000;
pub const DEFAULT_GOAL_STEPS: u32 = 400;
pub const DEFAULT_GOAL_MINUTES: u64 = 120;

/// What delegation needs from the host: the layered config (profiles and
/// `[delegation]`) and where profile paths resolve.
#[derive(Debug, Clone, Default)]
pub struct Setup {
    pub cfg: Config,
    pub base: Option<PathBuf>,
    pub home: Option<PathBuf>,
    /// The tole data dir (`<codecora home>/tole`). The delegation log and
    /// its queue live there, OUTSIDE every workspace, so no child's file
    /// tools can reach them. `None`: no delegation.
    pub data_dir: Option<PathBuf>,
    /// The machine probe; `None`: this machine's (`LinuxProbe`).
    pub probe: Option<SharedProbe>,
    /// The guard thresholds; `None`: the `[delegation]` keys of `cfg`.
    pub thresholds: Option<Thresholds>,
}

impl Setup {
    /// The machine guard with its registry in `dir`.
    pub fn guard(&self, dir: PathBuf) -> Guard {
        let t = self.thresholds.clone().unwrap_or_else(|| {
            let d = self.cfg.delegation.clone().unwrap_or_default();
            // Validated when the config was parsed.
            d.resource_thresholds().unwrap_or_default()
        });
        Guard::new(t, self.probe.clone(), dir)
    }
}

/// The delegation log of the session rooted at `root`:
/// `<data dir>/delegation/<hash of the canonical root>/delegation.jsonl`.
pub fn log_path(data_dir: &Path, root: &Path) -> Option<PathBuf> {
    let canon = root.canonicalize().ok()?;
    // FNV-1a 64: a stable, short directory name per workspace.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in canon.as_os_str().as_encoded_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(
        data_dir
            .join("delegation")
            .join(format!("{h:016x}"))
            .join(LOG_FILE),
    )
}

/// What a queued spawn keeps next to the log: only what carries no
/// authority. Allow list, budget, depth, mode, task, workspace and profile
/// are read back from the node the tree recorded, and the secrets are
/// recomputed, so a child that can write the queue file cannot widen a
/// queued sibling.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Extras {
    node: String,
    role: Option<String>,
    consumes: Option<Value>,
    keep_mailbox: bool,
    /// The tools a discussion's owner allowed this participant (#1039).
    /// Set only by [`Delegator::consult_participant`]; a queued extras file
    /// is written by this host alone, in the data dir outside every workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discussion: Option<tole_core::child_env::DiscussionScope>,
    /// The child's reasoning effort (#1481): an explicit `effort` on the
    /// spawn call, else the parent's effective effort at delegate time.
    /// No authority, like `role`: it rides the queue and is read back at
    /// launch, and a queue file without it (an older host) launches the
    /// child with no `--effort` flag, as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
}

/// Everything needed to start one child, built from the recorded node.
#[derive(Debug, Clone)]
struct Spec {
    node: String,
    bin: PathBuf,
    root: PathBuf,
    worktrees: bool,
    task: String,
    mode: Mode,
    profile: Option<String>,
    allow: Vec<String>,
    keep_secrets: Vec<String>,
    depth: u32,
    budget: Budget,
    role: Option<String>,
    consumes: Option<Value>,
    keep_mailbox: bool,
    /// An independent discussion participant (#704), read from the node.
    participant: bool,
    /// Its allowed tools (#1039); only ever read for a participant.
    discussion: Option<tole_core::child_env::DiscussionScope>,
    /// The child's reasoning effort (#1481), from the extras.
    effort: Option<String>,
}

/// One session's delegation host.
pub struct Delegator {
    bin: PathBuf,
    root: PathBuf,
    worktrees: bool,
    parent_allows: Vec<String>,
    /// The session's care: below `Configured` a child gets none of the owner's
    /// allow entries (the harness still adds its own report tool).
    care: crate::approvals::care::CareHandle,
    setup: Setup,
    log: PathBuf,
    /// This session's node: set in a delegated child, begun lazily at root.
    node: Mutex<Option<String>>,
    child: bool,
    guard: Guard,
    /// The guard's startup notes are shown once, on the first delegate.
    noted: std::sync::atomic::AtomicBool,
    /// This process's effective reasoning effort (#1481): what children
    /// inherit when the spawn call says nothing. Read once, at
    /// construction, from the startup gate
    /// ([`crate::config_apply::default_effort`]).
    parent_effort: Option<String>,
}

pub(super) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub use super::measured::{measured, MAX_MEASURED_BYTES};

pub(super) fn canonical(p: &Path) -> Result<String, String> {
    let c = p
        .canonicalize()
        .map_err(|e| format!("delegate: canonicalizing {}: {e}", p.display()))?;
    c.to_str()
        .map(str::to_string)
        .ok_or_else(|| format!("delegate: {} is not UTF-8", c.display()))
}

mod probe;

impl Delegator {
    /// The host for this session, or `None` where it may not delegate: a
    /// classic `agent_start` child, or a delegated child at the goal's depth.
    pub fn for_session(
        bin: PathBuf,
        root: PathBuf,
        worktrees: bool,
        parent_allows: Vec<String>,
        setup: Setup,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Option<Self> {
        // ONE canonical root for every key: the log path, the agents dir,
        // the agent dirs recorded as sessions and the poll lookups. A
        // workspace that cannot be canonicalized gets no delegate tool.
        let root = root.canonicalize().ok()?;
        // A discussion participant (#704) neither delegates nor starts a
        // discussion: no nested discussions, whatever its depth.
        if tole_core::child_env::discussion_participant(env) {
            return None;
        }
        let (log, node, child) = match tole_core::child_env::delegation(env) {
            Some((log, node)) => {
                let d = Delegation::open(FileStore::new(log.clone())).ok()?;
                if !d.may_delegate(&node) {
                    return None;
                }
                (log, Some(node), true)
            }
            None if tole_core::child_env::depth(env) >= 1 => return None,
            None => (log_path(setup.data_dir.as_deref()?, &root)?, None, false),
        };
        // One registry per machine: `<data dir>/delegation`, the log's
        // grandparent for the root and every delegated child alike.
        let guard = setup.guard(log.parent()?.parent()?.to_path_buf());
        Some(Self {
            bin,
            root,
            worktrees,
            parent_allows,
            care: Default::default(),
            setup,
            log,
            node: Mutex::new(node),
            child,
            guard,
            parent_effort: crate::config_apply::default_effort(),
            noted: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Follow the session's care level when a child is spawned, and tell the
    /// handle about this host so the care route can see unsettled children.
    pub fn with_care(mut self, care: crate::approvals::care::CareHandle) -> std::sync::Arc<Self> {
        self.care = care.clone();
        let host = std::sync::Arc::new(self);
        let probe: std::sync::Weak<dyn crate::approvals::care::ChildProbe> =
            std::sync::Arc::downgrade(&host) as _;
        care.set_probe(probe);
        host
    }

    /// Does this session get the agent-level approval tools (#714)? Only in
    /// `[delegation] approvals = "chain"`, and only where its own allow list
    /// holds a `delegate_decide` grant: the owner typed it, or the parent's
    /// list covered the profile's pattern (`child_allow` drops what it does
    /// not). Never for a discussion participant: it has no host at all.
    pub fn grants_decide(&self) -> bool {
        let mode = self.setup.cfg.delegation.as_ref().and_then(|d| d.approvals);
        mode == Some(tole_core::delegation_approvals::ApprovalsMode::Chain)
            && tole_core::delegation_approvals::has_decide_tool(&self.parent_allows)
    }

    /// The approvals store of this session's goal and this session's node
    /// (the level it decides as). `None` before a root has begun a goal. The
    /// node comes from the host's own state, never from a model string.
    pub fn level(&self) -> Option<(crate::delegated_approver::Store, String)> {
        let node = self.node.lock().ok()?.clone()?;
        Some((
            crate::delegated_approver::Store::new(self.log.clone()),
            node,
        ))
    }

    /// The approvals store of this host's goal, for a reader that is not a
    /// level of it: the discussion driver reading the owner's answers about a
    /// helper's tool requests (#1039). Read-only use.
    pub fn approvals_store(&self) -> crate::delegated_approver::Store {
        crate::delegated_approver::Store::new(self.log.clone())
    }

    /// The canonical workspace root every path of this host is keyed on.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Runs `f` on the log under its exclusive lock (milliseconds plus a
    /// spawn; never a child's run).
    fn locked<R>(
        &self,
        f: impl FnOnce(&mut Delegation<FileStore>) -> Result<R, String>,
    ) -> Result<R, String> {
        let dir = self.log.parent().ok_or("delegate: log has no directory")?;
        std::fs::create_dir_all(dir).map_err(|e| format!("delegate: {e}"))?;
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.log.with_extension("lock"))
            .map_err(|e| format!("delegate: lock: {e}"))?;
        lock.lock().map_err(|e| format!("delegate: lock: {e}"))?;
        let mut d =
            Delegation::open(FileStore::new(self.log.clone())).map_err(|e| e.to_string())?;
        let out = f(&mut d);
        drop(lock);
        out
    }

    fn limits(&self) -> (u32, u32) {
        let d = self.setup.cfg.delegation.clone().unwrap_or_default();
        (
            d.max_depth.unwrap_or(DEFAULT_MAX_DEPTH),
            d.max_live_processes.unwrap_or(DEFAULT_MAX_LIVE_PROCESSES),
        )
    }

    /// This session's node; at root, the goal is begun on first use.
    fn node_id(&self, d: &mut Delegation<FileStore>) -> Result<String, String> {
        let mut node = self.node.lock().map_err(|_| "delegate: poisoned")?;
        if let Some(n) = node.as_ref() {
            return Ok(n.clone());
        }
        let c = self.setup.cfg.delegation.clone().unwrap_or_default();
        let (max_depth, max_live) = self.limits();
        // Unique per process too: two hosts in one process may share a log.
        static GOALS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = GOALS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let id = format!("g-{:x}-{:x}-{n:x}", now(), std::process::id());
        let minutes = c.goal_minutes.unwrap_or(DEFAULT_GOAL_MINUTES);
        d.begin(
            &Goal {
                id: &id,
                task: "orchestrator",
                budget: Budget {
                    tokens: c.goal_budget.unwrap_or(DEFAULT_GOAL_BUDGET),
                    steps: c.goal_steps.unwrap_or(DEFAULT_GOAL_STEPS),
                    deadline: now().saturating_add(i64::try_from(minutes * 60).unwrap_or(i64::MAX)),
                },
                allow: &self.parent_allows,
                max_depth,
                max_live,
            },
            now(),
        )
        .map_err(|e| e.to_string())?;
        *node = Some(id.clone());
        Ok(id)
    }

    /// Settles every running child whose process is gone as a finished run
    /// ([`settle_finished`]), then lets the tree cancel queued children of
    /// settled parents.
    fn recover(d: &mut Delegation<FileStore>) -> Result<(), String> {
        Self::recover_with(d, lease_alive)
    }

    /// [`Self::recover`] with the liveness probe given. It is asked ONCE per
    /// running node (#712): a child that exits between two probes (its
    /// report written just before) must not be seen alive by the first and
    /// gone by the second, which settled it `interrupted` ("process gone")
    /// and threw its report away. A node alive at the probe stays running
    /// until the next poll settles it with its report.
    fn recover_with(
        d: &mut Delegation<FileStore>,
        alive: impl Fn(&tole_core::ledger::Lease) -> bool,
    ) -> Result<(), String> {
        let gone: Vec<Node> = d
            .nodes()
            .filter(|n| n.status == tole_core::delegation::NodeStatus::Running)
            .filter(|n| n.lease.is_some_and(|l| !alive(&l)))
            .cloned()
            .collect();
        for n in &gone {
            settle_finished(d, n)?;
        }
        // Every node the probe found gone is settled above; the rest were
        // alive at the probe, so the tree does not probe them again.
        d.recover(
            now(),
            |_| true,
            |n| n.session.as_deref().map(Path::new).and_then(measured),
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    fn delegate(&self, input: &Value) -> Result<Value, String> {
        self.delegate_as(input, false, None)
    }

    /// `delegate`, as an independent discussion participant when
    /// `participant` (#704): the child's allow list is empty (the profile's
    /// patterns are not carried over, so nothing of the profile or the
    /// caller's allow list can approve a Write) and it launches read-only.
    fn delegate_as(
        &self,
        input: &Value,
        participant: bool,
        scope: Option<&tole_core::child_env::DiscussionScope>,
    ) -> Result<Value, String> {
        let s = |k: &str| input.get(k).and_then(Value::as_str).map(str::to_string);
        let task = tole_core::action_summary::task_text(input, &["task", "prompt"])
            .ok_or("delegate: missing or empty 'task'")?;
        let mode = crate::spawned::mode_of(s("mode").as_deref(), s("role").as_deref())?;
        // #1481: the child's effort, resolved before the log lock so a bad
        // explicit level refuses without touching the tree.
        let effort = child_effort(s("effort").as_deref(), self.parent_effort.clone())?;
        let requested = tole_core::action_summary::requested_allow(input);
        let profile = match s("profile") {
            None => None,
            Some(name) => {
                if !requested.is_empty() {
                    return Err(
                        "delegate: a profile brings its own allow list; drop 'allow'".into(),
                    );
                }
                Some(crate::profile::Profile::resolve(
                    &self.setup.cfg,
                    &name,
                    self.setup.base.as_deref(),
                    self.setup.home.as_deref(),
                )?)
            }
        };
        let profile_allow = match &profile {
            Some(_) if participant => Vec::new(),
            Some(p) => p.allow.clone(),
            None if requested.is_empty() => self.parent_allows.clone(),
            None => requested,
        };
        // Under `ask_first` none of the owner's allow entries reach a child: only the
        // denies stay (the harness adds the child's report tool after this).
        let profile_allow = self.care.restrict(&profile_allow);
        let (tokens, steps, minutes) = tole_core::action_summary::budget_numbers(input);
        let budget = BudgetRequest {
            tokens,
            steps: steps.map(|n| u32::try_from(n).unwrap_or(u32::MAX)),
            minutes,
        };
        let workspace = canonical(&self.root)?;
        self.locked(|d| {
            Self::recover(d)?;
            let node = self.node_id(d)?;
            if !d.may_delegate(&node) {
                return Err(format!("delegate: `{node}` is at the goal's depth limit"));
            }
            let me = d.poll(&node).ok_or("delegate: own node missing")?;
            let own = match (self.child, me.session.as_deref()) {
                (true, Some(dir)) => measured(Path::new(dir)).unwrap_or(me.own).max(me.own),
                _ => me.own,
            };
            let goal = me.goal_id.clone();
            if mode == Mode::Execute {
                if let Some((p, h)) = lease_blocked(d, &workspace, self.worktrees) {
                    return Err(format!(
                        "delegate: `{p}` is write-leased by `{h}`; wait for it, delegate \
                         `consult` work, or run with --agents-worktree"
                    ));
                }
            }
            let req = DelegateRequest {
                profile: profile.as_ref().map_or("-", |p| p.name.as_str()),
                task: &task,
                mode,
                budget,
                profile_allow: &profile_allow,
                workspace: Some(&workspace),
            };
            let h = d
                .delegate(&node, &req, own, now())
                .map_err(|e| e.to_string())?;
            let extras = Extras {
                node: h.node_id.clone(),
                role: s("role"),
                consumes: input.get("consumes").cloned(),
                keep_mailbox: input.get("keep_mailbox").and_then(Value::as_bool) == Some(true),
                effort,
                discussion: scope.filter(|_| participant).cloned(),
            };
            let mut out = json!({
                "node": h.node_id, "depth": h.depth, "mode": mode,
                "budget": {"tokens": h.budget.tokens, "steps": h.budget.steps,
                           "deadline": h.budget.deadline},
                "allow": h.allow, "dropped": h.dropped,
            });
            // Strict FIFO: the new node joins the queue and the queue drains in
            // log order, so it never starts ahead of an older queued node.
            self.queue(&extras)?;
            let mut others = Vec::new();
            let mut mine = None;
            let (started, held) = self.drain(d, &goal)?;
            let queue = queue_view(d, &goal, held.as_deref());
            if !self.noted.swap(true, std::sync::atomic::Ordering::Relaxed) {
                let paths = self.guard_paths();
                let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
                let notes = tole_core::resource_guard::startup_notes(&*self.guard.probe.0, &refs);
                if !notes.is_empty() {
                    out["guard_notes"] = json!(notes);
                }
            }
            for (id, v) in started {
                if id == h.node_id {
                    mine = Some(v);
                } else {
                    others.push(json!({"node": id, "result": v}));
                }
            }
            out["started_from_queue"] = json!(others);
            match mine {
                Some(v) if v.get("error").is_some() => Err(format!(
                    "delegate: starting `{}` failed: {}",
                    h.node_id, v["error"]
                )),
                Some(v) => {
                    for (k, v) in v.as_object().into_iter().flatten() {
                        out[k] = v.clone();
                    }
                    Ok(out)
                }
                None => {
                    out["queued"] = json!(true);
                    out["note"] = json!(
                        "queued: it starts, in order, when the live-process limit, the machine \
                         guard and the workspace lease allow (on a later delegate or poll)"
                    );
                    if let Some(me) = queue.iter().find(|q| q["node"] == json!(h.node_id)) {
                        out["queued_reason"] = me["queued_reason"].clone();
                        out["waited_secs"] = me["waited_secs"].clone();
                    }
                    out["queue"] = json!(queue);
                    Ok(out)
                }
            }
        })
    }

    /// The launch spec of a recorded node: authority from the log, secrets
    /// recomputed (parent grant ∩ the profile's grants), extras from `x`.
    fn spec_for(&self, d: &Delegation<FileStore>, x: &Extras) -> Result<Spec, String> {
        let n = d.poll(&x.node).ok_or("delegate: node missing")?;
        let profile = n.profile.clone().filter(|p| p != "-");
        // This session's grant: the secrets it holds that its `[secrets]`
        // release binds to some tool (#598); a profile narrows it.
        let held = self.setup.cfg.release().held_grants();
        let keep_secrets = match &profile {
            None => held,
            Some(name) => crate::profile::Profile::resolve(
                &self.setup.cfg,
                name,
                self.setup.base.as_deref(),
                self.setup.home.as_deref(),
            )?
            .granted(&held),
        };
        Ok(Spec {
            node: n.id.clone(),
            bin: self.bin.clone(),
            root: PathBuf::from(
                n.workspace
                    .as_deref()
                    .ok_or("delegate: node has no workspace")?,
            ),
            worktrees: self.worktrees,
            task: n.task.clone(),
            mode: n.mode,
            profile,
            allow: n.allow.clone(),
            keep_secrets,
            depth: n.depth,
            budget: n.budget,
            role: x.role.clone(),
            consumes: x.consumes.clone(),
            keep_mailbox: x.keep_mailbox,
            participant: n.mode == Mode::Consult && n.task.starts_with(PARTICIPANT_MARKER),
            discussion: x.discussion.clone(),
            effort: x.effort.clone(),
        })
    }

    /// Disk paths the guard checks: the data dir, the workspace and, with
    /// worktrees, their directory.
    fn guard_paths(&self) -> Vec<PathBuf> {
        let mut p = vec![self.guard.dir.clone(), self.root.clone()];
        if self.worktrees {
            p.push(self.root.join(".tole-worktrees"));
        }
        crate::machine_guard::disk_paths(&p)
    }

    /// Starts `task` as a read-only (`consult`) child of this session,
    /// optionally as `profile`, with `tokens` carved from this session's
    /// budget; every cap, the lease rules and the machine guard apply as
    /// for the `delegate` tool. Returns the child's node id.
    pub fn consult(&self, profile: &str, task: &str, tokens: u64) -> Result<String, String> {
        let out = self.delegate(&json!({
            "task": task, "profile": profile, "mode": "consult",
            "budget": {"tokens": tokens},
        }))?;
        out["node"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "delegate: no node id".into())
    }

    /// Starts `task` (which must start with [`PARTICIPANT_MARKER`]) as an
    /// independent discussion participant (#704): a `consult` child as
    /// `profile`, with `tokens` carved from this session's budget, under
    /// every cap, the lease rules and the machine guard of `delegate`, but
    /// read-only: plan mode, an empty allow list and the participant marker
    /// in its environment. Any Write it wants is denied (fail closed); the
    /// owner's approval surface for it is #714. Returns the node id.
    ///
    /// With `scope` (#1039) the child is also told which connected tools its
    /// owner allowed it and which are already approved for this discussion;
    /// it keeps those tools registered, asks the owner for the first call of
    /// each and may not use any other. Everything else about it is unchanged.
    pub fn consult_participant(
        &self,
        profile: &str,
        task: &str,
        tokens: u64,
        scope: Option<&tole_core::child_env::DiscussionScope>,
    ) -> Result<String, String> {
        if !task.starts_with(PARTICIPANT_MARKER) {
            return Err("delegate: a participant's task starts with its call marker".into());
        }
        let out = self.delegate_as(
            &json!({
                "task": task, "profile": profile, "mode": "consult",
                "budget": {"tokens": tokens},
            }),
            true,
            scope,
        )?;
        out["node"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "delegate: no node id".into())
    }

    /// The newest child of this session whose task starts with `marker`:
    /// in a delegated child, a direct child of its own node; at the root
    /// (whose goal is new in every process), a direct child of any goal of
    /// this workspace's log. A child's own children (depth 2 and below) are
    /// never searched, so a child cannot plant a match.
    pub fn find_child(&self, marker: &str) -> Result<Option<String>, String> {
        self.find_direct(|n| n.task.starts_with(marker))
    }

    fn find_direct(&self, pred: impl Fn(&Node) -> bool) -> Result<Option<String>, String> {
        let me = self.node.lock().map_err(|_| "delegate: poisoned")?.clone();
        if self.child && me.is_none() {
            return Ok(None);
        }
        self.locked(|d| {
            let mine = |n: &Node| match (&me, self.child) {
                (Some(me), true) => n.parent.as_deref() == Some(me.as_str()),
                _ => n
                    .parent
                    .as_deref()
                    .and_then(|p| d.poll(p))
                    .is_some_and(|p| p.parent.is_none()),
            };
            Ok(d.nodes()
                .filter(|n| mine(n) && pred(n))
                .max_by_key(|n| n.seq)
                .map(|n| n.id.clone()))
        })
    }

    /// The layered config and profile roots this session runs with.
    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    /// May this session seat `profile` in a discussion? The profile must
    /// exist in the user config and every allow pattern it carries must be
    /// covered by this session's own allow list: a discussion never seats a
    /// profile that could hold more than the caller (the cover rule
    /// `delegate` applies to a child, here a refusal instead of a trim).
    pub fn may_seat(&self, profile: &str) -> Result<(), String> {
        let p = crate::profile::Profile::resolve(
            &self.setup.cfg,
            profile,
            self.setup.base.as_deref(),
            self.setup.home.as_deref(),
        )?;
        let (_, dropped) = tole_core::delegation::child_allow(&self.parent_allows, &p.allow);
        if dropped.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "profile `{profile}` may hold allow patterns this session does not ({}): it \
                 cannot take part in your discussion",
                dropped.join(", ")
            ))
        }
    }

    /// Carves a discussion's budget from this session's remaining budget (as
    /// `delegate` does for a child: `tokens` or half of what is left, never
    /// more) and records it as a running `consult` node, so the tree charges
    /// the parent what the discussion spends and a crash never refunds it.
    /// Returns the node and the tokens carved. The node's profile is
    /// [`DISCUSSION_PROFILE`], a name no config profile can have, so only
    /// this host can make one.
    pub fn carve_discussion(&self, id: &str, tokens: Option<u64>) -> Result<(String, u64), String> {
        self.locked(|d| {
            Self::recover(d)?;
            let node = self.node_id(d)?;
            if !d.may_delegate(&node) {
                return Err(format!("discuss: `{node}` is at the goal's depth limit"));
            }
            let me = d.poll(&node).ok_or("discuss: own node missing")?;
            let own = match (self.child, me.session.as_deref()) {
                (true, Some(dir)) => measured(Path::new(dir)).unwrap_or(me.own).max(me.own),
                _ => me.own,
            };
            let req = DelegateRequest {
                profile: DISCUSSION_PROFILE,
                task: &discussion_task(id),
                mode: Mode::Consult,
                budget: BudgetRequest {
                    tokens,
                    steps: Some(1),
                    minutes: None,
                },
                profile_allow: &[],
                workspace: None,
            };
            let h = d
                .delegate(&node, &req, own, now())
                .map_err(|e| e.to_string())?;
            if let Err(e) = d.start(&h.node_id, lease_of(std::process::id()), None, now()) {
                let _ = d.settle(
                    &h.node_id,
                    Outcome::Cancelled,
                    Spend::default(),
                    None,
                    Some("it could not start"),
                    now(),
                );
                return Err(format!("discuss: {e}"));
            }
            Ok((h.node_id, h.budget.tokens))
        })
    }

    /// The node of discussion `id` if THIS session started it (a direct
    /// child with the host-only profile and task), else `None`. A model
    /// manages only its own discussions: it cannot read or stop the owner's
    /// or a sibling's.
    pub fn discussion_node(&self, id: &str) -> Result<Option<String>, String> {
        let task = discussion_task(id);
        self.find_direct(|n| n.profile.as_deref() == Some(DISCUSSION_PROFILE) && n.task == task)
    }

    /// Settles discussion node `node` at what the ledger counted, with the
    /// host-built outcome as its report (never model text). Settling twice
    /// is a no-op.
    pub fn settle_discussion(
        &self,
        node: &str,
        spent: u64,
        summary: &str,
        risks: Vec<String>,
    ) -> Result<(), String> {
        self.locked(|d| {
            if d.poll(node).is_none_or(|n| n.status.is_terminal()) {
                return Ok(());
            }
            let report = tole_core::delegation::Report {
                summary: summary.to_string(),
                risks,
                ..Default::default()
            };
            d.settle(
                node,
                Outcome::Ok,
                Spend {
                    tokens: spent,
                    steps: 0,
                },
                Some(report),
                None,
                now(),
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        })
    }

    /// Node `id` once it has ended (settled with its measured usage and its
    /// report, as a poll would), else `None`; starts queued children as
    /// the limits allow.
    pub fn poll_node(&self, id: &str) -> Result<Option<Node>, String> {
        self.locked(|d| {
            Self::recover(d)?;
            let goal = d.poll(id).ok_or("delegate: no such node")?.goal_id.clone();
            self.drain(d, &goal)?;
            let n = d.poll(id).ok_or("delegate: node vanished")?;
            Ok(n.status.is_terminal().then(|| n.clone()))
        })
    }

    fn poll(&self, inner: &AgentPollTool, input: Value) -> Result<Value, String> {
        let mut out = inner.execute(input)?;
        if out.get("running").and_then(Value::as_bool) != Some(false) {
            return Ok(out);
        }
        let Some(agent) = out.get("agent").and_then(Value::as_str).map(str::to_string) else {
            return Ok(out);
        };
        let Some(dir) = tole_core::agents::agent_dir(&self.root, &agent) else {
            return Ok(out);
        };
        let session = dir.to_string_lossy().into_owned();
        let view = self.locked(|d| {
            let Some(n) = d.by_session(&session).cloned() else {
                Self::recover(d)?;
                return Ok(None);
            };
            // The polled child is settled with its report and usage, then
            // every other child whose process is gone the same way.
            if !n.status.is_terminal() {
                settle_finished(d, &n)?;
            }
            Self::recover(d)?;
            let (started, held) = self.drain(d, &n.goal_id)?;
            let started: Vec<String> = started.into_iter().map(|(id, _)| id).collect();
            let queue = queue_view(d, &n.goal_id, held.as_deref());
            let n = d.poll(&n.id).ok_or("delegate: node vanished")?;
            Ok(Some(json!({
                "node": n.id, "status": n.status, "reason": n.reason,
                "used": n.used.map(|u| json!({"tokens": u.tokens, "steps": u.steps})),
                "report": n.report.as_ref().map(tole_core::delegation_report::fenced),
                "started_from_queue": started,
                "queue": queue,
            })))
        })?;
        if let Some(v) = view {
            out["delegation"] = v;
        }
        Ok(out)
    }
}

/// Is `dir` a plain directory at its canonical path (no symlink anywhere in
/// it)? The parent reads a child's report and usage only through such a
/// path, so a child cannot point them at another file.
fn plain_dir(dir: &Path) -> bool {
    dir.canonicalize().is_ok_and(|c| c == dir)
        && std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
}

/// Settles a child that has ended as a run: charged its measured session
/// usage (its whole carve when that cannot be read), with the report the
/// PARENT reads from the child's agent dir (capped, cleaned, never through
/// a symlink). The tree makes it `done` only with a complete report, else
/// `incomplete` with the reasons.
fn settle_finished(d: &mut Delegation<FileStore>, n: &Node) -> Result<(), String> {
    let dir = n
        .session
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| plain_dir(p));
    let (report, why) = match &dir {
        None => (
            None,
            Some("its agent dir is missing or not a plain directory".to_string()),
        ),
        Some(dir) => match tole_core::delegation_report::read(
            &dir.join(tole_core::delegation_report::REPORT_FILE),
        ) {
            Ok(r) => (r, None),
            Err(e) => (None, Some(format!("report refused: {e}"))),
        },
    };
    let used = dir
        .as_deref()
        .and_then(measured)
        .unwrap_or_else(|| Spend::all_of(n.budget));
    d.settle(&n.id, Outcome::Ok, used, report, why.as_deref(), now())
        .map(|_| ())
        .map_err(|e| e.to_string())
}

mod queue;

use queue::{lease_blocked, queue_view};

mod tools;

pub use tools::{DelegatePollTool, DelegateTool};

/// #1481: the reasoning effort a delegate child is launched with. An
/// explicit `effort` on the spawn call wins over the parent's effective
/// effort; neither set means no `--effort` flag, so the child keeps its own
/// resolution chain (env, config, and — a direct `tole mission` only — the
/// #1477 low default). The explicit level is validated and canonicalized
/// like `--effort` is (case and surrounding space forgiven).
fn child_effort(
    explicit: Option<&str>,
    inherited: Option<String>,
) -> Result<Option<String>, String> {
    match explicit {
        Some(raw) => tole_core::openai::parse_reasoning_effort(raw)
            .map(Some)
            .map_err(|e| format!("delegate: {e}")),
        None => Ok(inherited),
    }
}

#[cfg(test)]
#[path = "delegate_tests.rs"]
mod tests;
