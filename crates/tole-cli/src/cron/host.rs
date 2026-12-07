//! The cron work a running `tole serve` does (#579, #581): the minute ticker
//! and the resume of a run parked on an approval.

use std::path::Path;

use super::{daily_token_cap, default_dir, max_concurrent, now, tick, webhooks, TickOptions};
use tole_core::ledger::RunStatus;

/// The `tole serve --cron` ticker: one pass per minute, just after the
/// minute boundary (cron occurrences are minute-aligned; jobs saved by
/// another process are seen at the next pass). Each pass runs on its own
/// thread, so a long run never delays the next minute's jobs (a job whose
/// run is still going is not due again). Agent runs park non-allowlisted
/// Writes in `approvals`. Returns once `stop` is set (#1014): no new pass
/// starts, and a pass already running is not waited for (the ledger recovers a
/// run it cut short, as after a crash). A failed pass is logged.
pub fn serve_ticker(
    dir: &Path,
    approvals: std::sync::Arc<crate::approvals::ApprovalQueue>,
    stop: &std::sync::atomic::AtomicBool,
) {
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let opts = TickOptions {
            max_concurrent: max_concurrent(None),
            approvals: Some(std::sync::Arc::clone(&approvals)),
            daily_token_cap: daily_token_cap(),
            webhooks: webhooks(),
        };
        let dir = dir.to_path_buf();
        std::thread::spawn(move || pass(&dir, &opts));
        let wait = 60 - now().rem_euclid(60) + 1;
        crate::serve_support::shutdown::sleep_unless(
            stop,
            std::time::Duration::from_secs(wait as u64),
        );
    }
}

/// True when an unresumed cron run is parked on `session_id`'s approval: the
/// one case where an Allow for a session `tole serve` does not host resumes
/// anything. Reads the ledger under its lock; an `Err` means "could not
/// tell" and must not be taken as "no".
pub fn has_parked_run(session_id: &str) -> anyhow::Result<bool> {
    tick::has_parked(&default_dir()?, session_id)
}

/// `/approvals` allow on a cron run's session (#581, serve route): resumes
/// the parked run with the same options as the in-process ticker.
pub fn resume_after_approval(
    approvals: std::sync::Arc<crate::approvals::ApprovalQueue>,
    session_id: &str,
) -> anyhow::Result<Option<(String, RunStatus)>> {
    let opts = TickOptions {
        max_concurrent: 1,
        approvals: Some(approvals),
        daily_token_cap: daily_token_cap(),
        webhooks: webhooks(),
    };
    tick::resume_parked(&default_dir()?, session_id, now(), &opts)
}

fn pass(dir: &Path, opts: &TickOptions) {
    match tick(dir, now(), opts) {
        Ok(r) if !r.ran.is_empty() || r.recovered > 0 || r.blocked > 0 || r.missed > 0 => {
            eprintln!(
                "tole serve: cron tick ran {}, recovered {}, missed {}, blocked {}",
                r.ran.len(),
                r.recovered,
                r.missed,
                r.blocked
            );
        }
        Ok(_) => {}
        Err(e) => eprintln!("tole serve: cron tick failed: {e:#}"),
    }
}
