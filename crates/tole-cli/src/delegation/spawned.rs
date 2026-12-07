//! The delegated children this process started (#994), so a server can end
//! them at shutdown instead of leaving them to run on until their deadline.
//!
//! `tole serve` calls [`terminate_all`] on each pass of its drain, waits until
//! [`pending`] is 0 (within the drain's grace) and then [`kill_all`]s what is
//! left; `tole acp` sends one SIGTERM at exit; a CLI session keeps its old
//! behavior. The child's process group is what is signalled: SIGTERM once,
//! SIGKILL after [`KILL_AFTER`]. A pid that another process reused, a pid of 0
//! or 1 and a lease without a start time are never signalled. A leader that is
//! gone still has its group ended while the group has a live member. Unix only:
//! elsewhere nothing is signalled.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tole_core::delegation::Mode;
use tole_core::ledger::Lease;

use crate::ledger_file::{group_alive, leader_gone, lease_alive, signal_group, Sig};

pub const KILL_AFTER: Duration = Duration::from_secs(5);

/// A child's lease and when it was sent SIGTERM (`None`: not yet).
type Child = (Lease, Option<Instant>);

static SPAWNED: Mutex<Vec<Child>> = Mutex::new(Vec::new());

/// Still ours to signal: the same live leader, or a gone leader and a group
/// with a live (not zombie) member.
fn ours(l: &Lease) -> bool {
    lease_alive(l) || (leader_gone(l) && group_alive(l.pid))
}

/// Records a child this process started (not one that could not be told from
/// another process later); returns the lease unchanged.
pub fn record(lease: Lease) -> Lease {
    if lease.pid > 1 && lease.start_time != 0 {
        let mut v = SPAWNED.lock().unwrap_or_else(|e| e.into_inner());
        v.retain(|(l, _)| ours(l));
        v.push((lease, None));
    }
    lease
}

/// One pass: SIGTERM to each group not yet sent one, SIGKILL to each that outlived
/// it by [`KILL_AFTER`]; gone ones are forgotten. Returns how many were signalled.
pub fn terminate_all() -> usize {
    let mut v = SPAWNED.lock().unwrap_or_else(|e| e.into_inner());
    let mut sent = 0;
    v.retain_mut(|(l, termed)| {
        if !ours(l) {
            return false;
        }
        match termed {
            None => {
                sent += usize::from(signal_group(l.pid, Sig::Term));
                *termed = Some(Instant::now());
                true
            }
            Some(at) if at.elapsed() >= KILL_AFTER => {
                sent += usize::from(signal_group(l.pid, Sig::Kill));
                false
            }
            Some(_) => true,
        }
    });
    sent
}

/// How many recorded children are still there to end.
pub fn pending() -> usize {
    let v = SPAWNED.lock().unwrap_or_else(|e| e.into_inner());
    v.iter().filter(|(l, _)| ours(l)).count()
}

/// SIGKILL to every recorded child still there; forgets them all (a drain's last step).
pub fn kill_all() {
    let mut v = SPAWNED.lock().unwrap_or_else(|e| e.into_inner());
    for (l, _) in v.drain(..).filter(|(l, _)| ours(l)) {
        signal_group(l.pid, Sig::Kill);
    }
}

/// The `mode` of a `delegate` request. A `consult` child runs in plan mode and
/// has no `handoff_submit`, so a `role` with it is refused at the start.
pub fn mode_of(mode: Option<&str>, role: Option<&str>) -> Result<Mode, String> {
    match (mode, role) {
        (None | Some("execute"), _) => Ok(Mode::Execute),
        (Some("consult"), None) => Ok(Mode::Consult),
        (Some("consult"), Some(_)) => Err("delegate: a consult child runs in plan mode and has \
                no handoff tool: drop 'role' or use mode execute"
            .into()),
        (Some(m), _) => Err(format!("delegate: mode {m:?} is not consult or execute")),
    }
}

/// May this `tole mission` run with `--plan-mode`? Only a discussion participant
/// or a delegated child (the log and node its launch sets); a plain one stays
/// refused. The variables are not authenticated: plan mode only removes tools.
pub fn may_plan(env: &dyn Fn(&str) -> Option<String>) -> bool {
    tole_core::child_env::discussion_participant(env)
        || tole_core::child_env::delegation(env).is_some()
}
