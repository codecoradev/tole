//! The spawn queue of the delegation host: what turns a recorded node into
//! a running child. [`Delegator::queue`] parks a spawn next to the log (the
//! extras carry no authority, see the parent module), [`Delegator::drain`]
//! starts queued children of a goal in log order while the goal's
//! live-process limit, the workspace leases and the machine guard allow,
//! and [`launch`] is the argv-and-exec of one recorded node.

use std::path::{Path, PathBuf};

use crate::ledger_file::{lease_alive, lease_of, FileStore};
use crate::machine_guard::Gate;
use serde_json::{json, Value};
use tole_core::agents::{AgentStartTool, ChildOpts};
use tole_core::delegation::{Delegation, Mode, Outcome, Spend};
use tole_core::tool::Tool as _;

use super::{canonical, measured, now, Delegator, Extras, Spec};

impl Delegator {
    pub(super) fn queue_dir(&self) -> PathBuf {
        self.log.with_extension("queued")
    }

    pub(super) fn queue(&self, extras: &Extras) -> Result<(), String> {
        let dir = self.queue_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("delegate: queue: {e}"))?;
        let body = serde_json::to_vec(extras).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(format!("{}.json", extras.node)), body)
            .map_err(|e| format!("delegate: queue: {e}"))
    }

    /// Starts queued children of `goal` in log order while the goal's
    /// live-process limit and the machine guard allow. It stops at the
    /// first one that must wait (FIFO: nothing jumps ahead of it) and
    /// returns why as the second value. Returns each started node with its
    /// launch output, or `{"error": ...}` when its launch failed (that node
    /// is settled `failed` and the drain goes on).
    pub(super) fn drain(
        &self,
        d: &mut Delegation<FileStore>,
        goal: &str,
    ) -> Result<Drained, String> {
        let (_, max_live) = self.limits();
        let paths = self.guard_paths();
        let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        let mut started = Vec::new();
        let held = loop {
            let live = d.live(goal);
            if live >= max_live.max(1) {
                break Some(format!(
                    "queued: {live} children of this goal are running (max_live_processes {})",
                    max_live.max(1)
                ));
            }
            let Some(next) = d.next_queued(goal).map(|n| n.id.clone()) else {
                break None;
            };
            let file = self.queue_dir().join(format!("{next}.json"));
            let extras = std::fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice::<Extras>(&b).ok())
                .filter(|x| x.node == next);
            let Some(extras) = extras else {
                let _ = std::fs::remove_file(&file);
                // Never started: it spent nothing.
                d.settle(
                    &next,
                    Outcome::Cancelled,
                    Spend::default(),
                    None,
                    Some("launch spec lost"),
                    now(),
                )
                .map_err(|e| e.to_string())?;
                continue;
            };
            let spec = match self.spec_for(d, &extras) {
                Ok(spec) => spec,
                Err(e) => {
                    // e.g. its profile is gone from the config: it never
                    // started, so it spent nothing.
                    let _ = std::fs::remove_file(&file);
                    d.settle(
                        &next,
                        Outcome::Cancelled,
                        Spend::default(),
                        None,
                        Some(&e),
                        now(),
                    )
                    .map_err(|e| e.to_string())?;
                    continue;
                }
            };
            if spec.mode == Mode::Execute {
                let ws = spec.root.to_string_lossy().into_owned();
                if let Some((p, h)) = lease_blocked(d, &ws, spec.worktrees) {
                    // Waits for the writer ahead of it.
                    break Some(format!("queued: `{p}` is write-leased by `{h}`"));
                }
            }
            let nice = self.guard.thresholds.child_nice;
            let gate = self
                .guard
                .gate(&refs, now().max(0) as u64, &lease_alive, || {
                    let _ = std::fs::remove_file(&file);
                    match launch(d, &spec, &self.log, nice) {
                        Ok(out) => {
                            let pid = out["pid"].as_u64().and_then(|p| u32::try_from(p).ok());
                            (out, pid.map(lease_of))
                        }
                        Err(e) => (json!({ "error": e }), None),
                    }
                })?;
            match gate {
                Gate::Started(out) => started.push((next, out)),
                Gate::Wait(reason) => break Some(reason),
            }
        };
        Ok((started, held))
    }
}

/// What a drain started (each node with its launch output) and, when it
/// stopped at a queued node, why.
pub(super) type Drained = (Vec<(String, Value)>, Option<String>);

/// The goal's queued nodes, oldest first, with how long each has waited
/// and why: the head carries the reason the drain stopped (`held`), the
/// rest wait behind it.
pub(super) fn queue_view(d: &Delegation<FileStore>, goal: &str, held: Option<&str>) -> Vec<Value> {
    let q: Vec<_> = d
        .queued()
        .into_iter()
        .filter(|n| n.goal_id == goal)
        .collect();
    let head = q.first().map(|n| n.id.clone()).unwrap_or_default();
    q.iter()
        .enumerate()
        .map(|(i, n)| {
            let reason = match (i, held) {
                (0, Some(r)) => r.to_string(),
                (0, None) => "queued: its parent has ended".to_string(),
                _ => format!("queued: behind `{head}` in the queue"),
            };
            json!({"node": n.id, "waited_secs": now().saturating_sub(n.at).max(0),
                   "queued_reason": reason})
        })
        .collect()
}

/// The live lease that blocks a new writer in `workspace` (canonical), as
/// `(path, holder)`. In place, the writer leases the whole workspace, so any
/// lease overlapping it blocks. With worktrees it gets a fresh directory
/// under `.tole-worktrees`, so only a lease on that dir or above it (someone
/// holding the whole workspace) blocks; sibling worktrees do not.
pub(super) fn lease_blocked(
    d: &Delegation<FileStore>,
    workspace: &str,
    worktrees: bool,
) -> Option<(String, String)> {
    if worktrees {
        d.lease_ancestor_conflict(&format!("{workspace}/.tole-worktrees"), "")
    } else {
        d.lease_conflict(workspace, "")
    }
}

/// Spawns the child of `spec` (under the log lock), records its start and,
/// for an `execute` child, its write lease on the canonical directory it
/// works in.
fn launch(
    d: &mut Delegation<FileStore>,
    spec: &Spec,
    log: &Path,
    nice: u32,
) -> Result<Value, String> {
    let minutes = ((spec.budget.deadline - now()).max(60) + 59) / 60;
    let mut command: Vec<std::ffi::OsString> = vec![
        "mission".into(),
        "--max-steps".into(),
        spec.budget.steps.to_string().into(),
        "--max-minutes".into(),
        minutes.to_string().into(),
        "--max-tokens".into(),
        spec.budget.tokens.to_string().into(),
    ];
    if let Some(p) = &spec.profile {
        command.extend(["--profile".into(), p.into()]);
    }
    if spec.participant || spec.mode == Mode::Consult {
        // `consult` never writes (#994): plan mode has no Write tool (report tool apart).
        command.push("--plan-mode".into());
    }
    if let Some(e) = &spec.effort {
        // #1481: the child's effort, explicit on the spawn call or the
        // parent's effective effort. A flag beats the child's own env and
        // config — the documented precedence.
        command.extend(["--effort".into(), e.into()]);
    }
    let mut start = AgentStartTool::new(spec.bin.clone(), spec.root.clone())
        .with_worktrees(spec.worktrees)
        .with_parent_allows(spec.allow.clone());
    start.max_concurrent = usize::MAX; // the delegation tree's guard rules
    start.opts = ChildOpts {
        command,
        depth: spec.depth,
        delegated: true,
        delegation: Some((log.to_path_buf(), spec.node.clone())),
        keep_secrets: spec.keep_secrets.clone(),
        nice: Some(nice),
        participant: spec.participant,
        // Only a participant has a scope (see `Extras::discussion`).
        discussion: spec.discussion.clone().filter(|_| spec.participant),
    };
    let mut input = json!({"prompt": spec.task, "keep_mailbox": spec.keep_mailbox});
    if let Some(r) = &spec.role {
        input["role"] = json!(r);
    }
    if let Some(c) = &spec.consumes {
        input["consumes"] = c.clone();
    }
    let out = match start.execute(input) {
        Ok(o) => o,
        Err(e) => {
            let _ = d.settle(
                &spec.node,
                Outcome::Failed,
                Spend::default(),
                None,
                Some(&e),
                now(),
            );
            return Err(e);
        }
    };
    let agent = out["agent"].as_str().unwrap_or_default().to_string();
    let pid = out["pid"]
        .as_u64()
        .and_then(|p| u32::try_from(p).ok())
        .unwrap_or(0);
    let dir = tole_core::agents::agent_dir(&spec.root, &agent)
        .ok_or_else(|| format!("delegate: invalid agent id {agent:?}"))?;
    d.start(
        &spec.node,
        crate::spawned::record(lease_of(pid)),
        Some(&dir.to_string_lossy()),
        now(),
    )
    .map_err(|e| e.to_string())?;
    if spec.mode == Mode::Execute {
        let cwd = out["worktree"]
            .as_str()
            .map_or(spec.root.clone(), PathBuf::from);
        let leased = canonical(&cwd).and_then(|p| {
            d.lease_write(&spec.node, &p, now())
                .map_err(|e| e.to_string())
        });
        if let Err(e) = leased {
            kill(pid);
            let used = measured(&dir).unwrap_or_else(|| Spend::all_of(spec.budget));
            let _ = d.settle(&spec.node, Outcome::Cancelled, used, None, Some(&e), now());
            return Err(e);
        }
    }
    Ok(out)
}

#[allow(unsafe_code)] // SAFETY: kill of a pid the delegation started; see the block.
pub(super) fn kill(pid: u32) {
    #[cfg(unix)]
    if let Ok(pid) = libc::pid_t::try_from(pid) {
        // SAFETY: plain signal to the child's own process group.
        unsafe {
            libc::kill(-pid, libc::SIGTERM);
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}
