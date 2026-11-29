//! The delegated children this process started (#994), so a server can end
//! them when it shuts down instead of leaving them to run on with their allow
//! list until their deadline.
//!
//! Only the process that spawned a child records it, and only a long-running
//! host calls [`terminate_all`] (`tole serve` at its drain). A CLI session
//! keeps its old behavior: its children outlive it. The record is the child's
//! lease (pid and start time) and the host's own kill function, so a pid that
//! another process reused after the child ended is never signalled:
//! [`terminate_all`] checks the lease is still alive first.

use std::sync::Mutex;

use tole_core::ledger::Lease;

use crate::ledger_file::lease_alive;

type Child = (Lease, fn(u32));

static SPAWNED: Mutex<Vec<Child>> = Mutex::new(Vec::new());

/// Records a child this process started and how to signal it; returns the
/// lease unchanged.
pub fn record(lease: Lease, kill: fn(u32)) -> Lease {
    let mut v = SPAWNED.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|(l, _)| lease_alive(l));
    v.push((lease, kill));
    lease
}

/// Signals every recorded child that is still the same live process and
/// forgets the others. Returns how many it signalled. Safe to call again: a
/// child that already ended is skipped.
pub fn terminate_all() -> usize {
    let mut v = SPAWNED.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|(l, _)| lease_alive(l));
    for (l, kill) in v.iter() {
        kill(l.pid);
    }
    v.len()
}
